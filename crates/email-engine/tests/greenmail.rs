//! The `MailTransport` contract against GreenMail in Docker (ADR 0007).
//!
//! Run with `cargo xtask test-integration`: it starts the pinned GreenMail
//! image with users `anna@pulse.example` / `anna-pw` and
//! `ben@pulse.example` / `ben-pw`, and sets `PULSE_GREENMAIL_HOST` and
//! `PULSE_GREENMAIL_{SMTP,SMTPS,IMAP,IMAPS}` to its published ports.
//!
//! The sender uses implicit TLS with a password; the recipient uses
//! STARTTLS with XOAUTH2 (GreenMail checks the token like a password), so
//! both TLS modes and both SASL paths run.

// Integration tests are test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

use std::sync::{Arc, Mutex};

use pulse_core::Secret;
use pulse_core::model::{
    Account, AuthMethod, Credentials, Endpoint, Envelope, SecretRef, Security, SendOutcome,
};
use pulse_core::ports::{MailTransport, SendAttempt};
use pulse_core::testing::contract::transport::{TRASH, TransportFixture, test_message};
use pulse_core::testing::fixtures::account_at;
use pulse_email::{EmailTransport, TlsTrust, TransportConfig, certificate_sha256};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Server {
    host: String,
    smtp: u16,
    smtps: u16,
    imap: u16,
    imaps: u16,
}

fn server() -> Server {
    let var = |name: &str| {
        std::env::var(name)
            .unwrap_or_else(|_| panic!("{name} is not set: run `cargo xtask test-integration`"))
    };
    let port = |name: &str| var(name).parse::<u16>().unwrap();
    Server {
        host: var("PULSE_GREENMAIL_HOST"),
        smtp: port("PULSE_GREENMAIL_SMTP"),
        smtps: port("PULSE_GREENMAIL_SMTPS"),
        imap: port("PULSE_GREENMAIL_IMAP"),
        imaps: port("PULSE_GREENMAIL_IMAPS"),
    }
}

/// Accepts any certificate and remembers it: only to learn GreenMail's
/// self-signed certificate, which the tests then pin.
#[derive(Debug)]
struct Recorder {
    seen: Mutex<Option<Vec<u8>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.seen.lock().unwrap() = Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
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
        rustls::crypto::verify_tls13_signature(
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

/// The SHA-256 of the certificate GreenMail presents on IMAPS.
async fn greenmail_certificate(server: &Server) -> [u8; 32] {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let recorder = Arc::new(Recorder {
        seen: Mutex::new(None),
        provider: Arc::clone(&provider),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((server.host.as_str(), server.imaps))
        .await
        .unwrap();
    let name = ServerName::try_from(server.host.clone()).unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    let der = recorder.seen.lock().unwrap().clone().unwrap();
    certificate_sha256(&der)
}

fn account(address: &str, imap: Endpoint, smtp: Endpoint, oauth: bool) -> Account {
    let mut account = account_at(address);
    let secret = SecretRef::for_account(account.id);
    account.auth = if oauth {
        AuthMethod::OAuth2(secret)
    } else {
        AuthMethod::Password(secret)
    };
    account.imap = imap;
    account.smtp = smtp;
    account
}

/// Creates `folder` for `login` over plain IMAP; a `NO` because it exists
/// already is fine. GreenMail creates nothing but INBOX.
async fn create_folder(server: &Server, login: &str, password: &str, folder: &str) {
    let tcp = tokio::net::TcpStream::connect((server.host.as_str(), server.imap))
        .await
        .unwrap();
    let (read, mut write) = tcp.into_split();
    let mut read = BufReader::new(read);
    let mut line = String::new();
    read.read_line(&mut line).await.unwrap(); // greeting
    let commands = [
        format!("LOGIN {login} {password}"),
        format!("CREATE {folder}"),
        "LOGOUT".to_owned(),
    ];
    for (n, command) in commands.iter().enumerate() {
        let tag = format!("c{n}");
        write
            .write_all(format!("{tag} {command}\r\n").as_bytes())
            .await
            .unwrap();
        loop {
            line.clear();
            if read.read_line(&mut line).await.unwrap() == 0 {
                return;
            }
            if line.starts_with(&format!("{tag} ")) {
                assert!(n != 0 || line.contains("OK"), "login refused: {line}");
                break;
            }
        }
    }
}

async fn fixture() -> TransportFixture {
    let server = server();
    create_folder(&server, "anna@pulse.example", "anna-pw", TRASH).await;
    let config = TransportConfig {
        trust: TlsTrust::Pinned(greenmail_certificate(&server).await),
        ..TransportConfig::default()
    };
    let endpoint = |port, security| Endpoint {
        host: server.host.clone(),
        port,
        security,
    };
    let password = |text: &str| Secret::from(text.to_owned());
    TransportFixture {
        transport: Arc::new(EmailTransport::new(config)),
        sender: account(
            "anna@pulse.example",
            endpoint(server.imaps, Security::Tls),
            endpoint(server.smtps, Security::Tls),
            false,
        ),
        sender_credentials: Credentials::Password(password("anna-pw")),
        recipient: account(
            "ben@pulse.example",
            endpoint(server.imap, Security::StartTls),
            endpoint(server.smtp, Security::StartTls),
            true,
        ),
        recipient_credentials: Credentials::OAuth2 {
            access_token: password("ben-pw"),
        },
        wrong_credentials: Credentials::Password(password("wrong")),
    }
}

mod contract {
    use super::*;

    pulse_core::mail_transport_contract_tests!(
        ignore = "needs GreenMail: cargo xtask test-integration",
        fixture().await
    );
}

/// SMTP with STARTTLS and XOAUTH2, the path Outlook uses.
#[tokio::test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
async fn starttls_and_xoauth2_submission_is_accepted() {
    let fixture = fixture().await;
    let (_, mime) = test_message(0);
    let envelope = Envelope::new(
        fixture.recipient.address.clone(),
        [fixture.sender.address.clone()],
    )
    .unwrap();
    let outcome = fixture
        .transport
        .send(
            &fixture.recipient,
            &fixture.recipient_credentials,
            &envelope,
            &mime,
            &SendAttempt::new(mime.len() as u64),
        )
        .await;
    assert_eq!(outcome.unwrap(), SendOutcome::Accepted);
}

/// The platform verifier refuses GreenMail's self-signed certificate.
#[tokio::test]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
async fn the_production_trust_refuses_a_self_signed_server() {
    let fixture = fixture().await;
    let transport = EmailTransport::new(TransportConfig::default());
    let error = transport
        .connect(&fixture.sender, &fixture.sender_credentials)
        .await
        .err()
        .unwrap();
    assert!(
        matches!(error, pulse_core::CoreError::Protocol(_)),
        "{error:?}"
    );
}
