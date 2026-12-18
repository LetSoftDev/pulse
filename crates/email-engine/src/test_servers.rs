//! Scripted IMAP and SMTP servers and a test certificate, for unit tests.
//! Each server handles one connection on `127.0.0.1` and returns what it
//! received, so tests can check both sides.

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::certificate_sha256;

/// A self-signed certificate for `localhost`.
pub(crate) struct TestCertificate {
    der: Vec<u8>,
    key: Vec<u8>,
}

impl TestCertificate {
    pub(crate) fn new() -> Self {
        let generated = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        Self {
            der: generated.cert.der().to_vec(),
            key: generated.signing_key.serialize_der(),
        }
    }

    pub(crate) fn sha256(&self) -> [u8; 32] {
        certificate_sha256(&self.der)
    }

    pub(crate) fn acceptor(&self) -> TlsAcceptor {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.clone()));
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(self.der.clone())], key)
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }
}

/// A listener on a random port and an acceptor for `certificate`.
pub(crate) async fn tls_listener(certificate: &TestCertificate) -> (TcpListener, TlsAcceptor) {
    (
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
        certificate.acceptor(),
    )
}

/// What the scripted SMTP server does once it has read the final dot.
#[derive(Clone, Copy)]
pub(crate) enum AfterDot {
    /// Sends this reply.
    Reply(&'static str),
    /// Closes the connection.
    Drop,
    /// Says nothing for longer than any test timeout.
    Silence,
}

/// The scripted SMTP server's answers. It speaks after the greeting: the
/// client is built on the TCP stream directly.
#[derive(Clone, Copy)]
pub(crate) struct SmtpScript {
    /// The reply to every `RCPT TO`.
    pub(crate) rcpt_reply: &'static str,
    /// The reply to `DATA`; `None` closes the connection instead.
    pub(crate) data_reply: Option<&'static str>,
    /// What happens after the final dot.
    pub(crate) after_dot: AfterDot,
}

impl SmtpScript {
    /// A server that accepts everything.
    pub(crate) fn accepting() -> Self {
        Self {
            rcpt_reply: "250 ok\r\n",
            data_reply: Some("354 go\r\n"),
            after_dot: AfterDot::Reply("250 queued\r\n"),
        }
    }
}

/// Runs `script` for one connection; returns its port and a task that
/// yields the message body it received (before un-stuffing).
pub(crate) async fn smtp_server(script: SmtpScript) -> (u16, JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let (read, mut write) = tcp.into_split();
        let mut read = BufReader::new(read);
        let mut body = Vec::new();
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap_or(0) == 0 {
                return body;
            }
            let reply = match line.get(..4).unwrap_or("") {
                "MAIL" | "RSET" => "250 ok\r\n",
                "RCPT" => script.rcpt_reply,
                "QUIT" => "221 bye\r\n",
                "DATA" => match script.data_reply {
                    Some(reply) => reply,
                    None => return body,
                },
                _ => "500 unknown\r\n",
            };
            write.write_all(reply.as_bytes()).await.unwrap();
            if line.starts_with("DATA") {
                loop {
                    let mut data_line = Vec::new();
                    if read.read_until(b'\n', &mut data_line).await.unwrap_or(0) == 0 {
                        return body;
                    }
                    if data_line == b".\r\n" {
                        break;
                    }
                    body.extend_from_slice(&data_line);
                }
                match script.after_dot {
                    AfterDot::Reply(reply) => write.write_all(reply.as_bytes()).await.unwrap(),
                    AfterDot::Drop => return body,
                    AfterDot::Silence => {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        return body;
                    }
                }
            }
        }
    });
    (port, task)
}
