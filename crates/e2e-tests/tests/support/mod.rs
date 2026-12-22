//! What the GreenMail tests share: the container's address, its
//! certificate pin and raw IMAP commands.

use std::sync::{Arc, Mutex};

use pulse_email::certificate_sha256;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// A variable `cargo xtask test-integration` sets.
pub fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set: run `cargo xtask test-integration`"))
}

/// A port the container publishes.
pub fn port(name: &str) -> u16 {
    env(name).parse().unwrap()
}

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
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The SHA-256 pin of GreenMail's self-signed certificate, read from a
/// TLS handshake that accepts anything (tests only).
pub async fn greenmail_certificate(host: &str, imaps: u16) -> [u8; 32] {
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
    let tcp = tokio::net::TcpStream::connect((host, imaps)).await.unwrap();
    let name = ServerName::try_from(host.to_owned()).unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    let der = recorder.seen.lock().unwrap().clone().unwrap();
    certificate_sha256(&der)
}

/// Runs `commands` as `login` over plain IMAP, one tagged command each,
/// and returns everything the server answered. GreenMail has no Sent
/// folder until a client creates one. A command with a literal
/// (`APPEND INBOX {5}\r\nhello`) sends what follows its first line once
/// the server asks for it.
pub async fn raw_imap(host: &str, login: &str, password: &str, commands: &[&str]) -> String {
    let tcp = tokio::net::TcpStream::connect((host, port("PULSE_GREENMAIL_IMAP")))
        .await
        .unwrap();
    let (read, mut write) = tcp.into_split();
    let mut read = BufReader::new(read);
    let mut answer = String::new();
    read.read_line(&mut answer).await.unwrap(); // greeting
    let login = format!("LOGIN {login} {password}");
    for (n, command) in std::iter::once(login.as_str())
        .chain(commands.iter().copied())
        .chain(["LOGOUT"])
        .enumerate()
    {
        let tag = format!("t{n}");
        let (line, literal) = command.split_once("\r\n").unwrap_or((command, ""));
        write
            .write_all(format!("{tag} {line}\r\n").as_bytes())
            .await
            .unwrap();
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                return answer;
            }
            answer.push_str(&line);
            if line.starts_with('+') {
                write
                    .write_all(format!("{literal}\r\n").as_bytes())
                    .await
                    .unwrap();
            }
            if line.starts_with(&format!("{tag} ")) {
                break;
            }
        }
    }
    answer
}
