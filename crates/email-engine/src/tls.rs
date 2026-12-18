//! TLS for IMAP and SMTP: rustls with the aws-lc-rs provider (ADR 0007).

use std::fmt;
use std::sync::Arc;

use rustls::ClientConfig;
use rustls::crypto::CryptoProvider;

use crate::EmailError;
#[cfg(any(test, feature = "test-pinning"))]
pub use pinned::certificate_sha256;

/// Which server certificates are accepted.
#[derive(Clone, PartialEq, Eq)]
pub enum TlsTrust {
    /// The OS trust store with its revocation checks, as Mail.app uses
    /// (ADR 0007). The only choice in the app.
    Platform,
    /// Exactly one certificate, by the SHA-256 of its DER bytes: a test
    /// server's self-signed certificate. Only with the `test-pinning`
    /// feature, which the app never enables.
    #[cfg(any(test, feature = "test-pinning"))]
    Pinned([u8; 32]),
}

impl fmt::Debug for TlsTrust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Platform => f.write_str("Platform"),
            #[cfg(any(test, feature = "test-pinning"))]
            Self::Pinned(_) => f.write_str("Pinned"),
        }
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// A rustls client config for `trust`: TLS 1.2 and 1.3 only.
pub(crate) fn client_config(trust: &TlsTrust) -> Result<Arc<ClientConfig>, EmailError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| EmailError::Tls)?;
    let config = match trust {
        TlsTrust::Platform => builder
            .with_platform_verifier()
            .map_err(|_| EmailError::Tls)?
            .with_no_client_auth(),
        #[cfg(any(test, feature = "test-pinning"))]
        TlsTrust::Pinned(sha256) => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(pinned::PinnedCertificate {
                sha256: *sha256,
                provider,
            }))
            .with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

/// Trusting one test certificate (`test-pinning` feature only).
#[cfg(any(test, feature = "test-pinning"))]
mod pinned {
    use std::sync::Arc;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};
    use sha2::{Digest, Sha256};

    /// The SHA-256 of a certificate's DER bytes, for [`crate::TlsTrust::Pinned`].
    #[must_use]
    pub fn certificate_sha256(der: &[u8]) -> [u8; 32] {
        Sha256::digest(der).into()
    }

    /// Accepts one certificate by fingerprint; signatures are still checked
    /// with the provider's algorithms.
    #[derive(Debug)]
    pub(super) struct PinnedCertificate {
        pub(super) sha256: [u8; 32],
        pub(super) provider: Arc<CryptoProvider>,
    }

    impl ServerCertVerifier for PinnedCertificate {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            if certificate_sha256(end_entity.as_ref()) == self.sha256 {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(
                    rustls::CertificateError::ApplicationVerificationFailure,
                ))
            }
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_servers::{TestCertificate, tls_listener};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A TLS handshake with a test server presenting `server`.
    async fn handshake(server: &TestCertificate, trust: &TlsTrust) -> std::io::Result<()> {
        let (listener, acceptor) = tls_listener(server).await;
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            if let Ok(mut tls) = acceptor.accept(tcp).await {
                tls.write_all(b"hi").await.ok();
                tls.shutdown().await.ok();
            }
        });
        let connector = tokio_rustls::TlsConnector::from(client_config(trust).unwrap());
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let mut tls = connector.connect(name, tcp).await?;
        let mut greeting = Vec::new();
        tls.read_to_end(&mut greeting).await?;
        assert_eq!(greeting, b"hi");
        Ok(())
    }

    fn is_untrusted(error: &std::io::Error) -> bool {
        let tls = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>());
        matches!(tls, Some(rustls::Error::InvalidCertificate(_)))
    }

    #[tokio::test]
    async fn the_pinned_certificate_is_accepted_and_any_other_refused() {
        let server = TestCertificate::new();
        handshake(&server, &TlsTrust::Pinned(server.sha256()))
            .await
            .unwrap();
        let error = handshake(&server, &TlsTrust::Pinned([0; 32]))
            .await
            .unwrap_err();
        assert!(is_untrusted(&error), "{error:?}");
    }

    /// A self-signed certificate is not in the OS trust store.
    #[tokio::test]
    async fn the_platform_verifier_refuses_a_self_signed_certificate() {
        let server = TestCertificate::new();
        let error = handshake(&server, &TlsTrust::Platform).await.unwrap_err();
        assert!(is_untrusted(&error), "{error:?}");
    }

    #[test]
    fn debug_does_not_print_the_fingerprint() {
        assert_eq!(format!("{:?}", TlsTrust::Pinned([7; 32])), "Pinned");
    }
}
