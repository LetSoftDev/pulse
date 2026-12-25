//! Scripted IMAP and SMTP servers and a test certificate, for unit tests.
//! Each server handles one connection on `127.0.0.1` and returns what it
//! received, so tests can check both sides.

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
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

/// One step of a scripted IMAP session: the command expected after the
/// tag (a prefix), and the reply with `{tag}` for the tag.
pub(crate) type ImapStep = (&'static str, &'static str);

/// Runs a scripted IMAP session over plain TCP: sends `greeting`, then
/// answers each step in order. `AUTHENTICATE` and `APPEND` get a
/// continuation and their data is read, unless an `APPEND` reply starts
/// with `{now}`: then it is sent instead of the continuation; `IDLE` gets `+ idling`, then
/// `idle_push` (if any; before `+ idling` if it starts with `{now}`), and
/// waits for `DONE`. A reply may contain
/// `{pause}` (200 ms of silence) or be `{stall}` (5 s of silence, then the
/// end). Returns the lines received.
pub(crate) async fn imap_server(
    greeting: &'static str,
    steps: Vec<ImapStep>,
    idle_push: Option<&'static str>,
) -> (u16, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let (read, mut write) = tcp.into_split();
        let mut read = BufReader::new(read);
        write.write_all(greeting.as_bytes()).await.unwrap();
        let mut seen = Vec::new();
        for (expected, reply) in steps {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let (tag, command) = line.split_once(' ').unwrap();
            assert!(
                command.starts_with(expected),
                "expected {expected:?}, got {command:?}"
            );
            seen.push(command.trim_end().to_owned());
            if expected.starts_with("AUTHENTICATE") {
                write.write_all(b"+ \r\n").await.unwrap();
                let mut response = String::new();
                read.read_line(&mut response).await.unwrap();
                seen.push(response.trim_end().to_owned());
            } else if expected.starts_with("APPEND") && !reply.starts_with("{now}") {
                write.write_all(b"+ go\r\n").await.unwrap();
                let size: usize = command
                    .rsplit('{')
                    .next()
                    .unwrap()
                    .trim_end()
                    .trim_end_matches('}')
                    .parse()
                    .unwrap();
                let mut literal = vec![0; size + 2];
                read.read_exact(&mut literal).await.unwrap();
            } else if expected.starts_with("IDLE") {
                let push = idle_push.unwrap_or_default();
                let answer = match push.strip_prefix("{now}") {
                    Some(early) => format!("{early}+ idling\r\n"),
                    None => format!("+ idling\r\n{push}"),
                };
                write.write_all(answer.as_bytes()).await.unwrap();
                let mut done = String::new();
                read.read_line(&mut done).await.unwrap();
                seen.push(done.trim_end().to_owned());
            }
            if reply == "{stall}" {
                tokio::time::sleep(Duration::from_secs(5)).await;
                break;
            }
            // `{pause}` in a reply: a slow server, 200 ms between pieces.
            let reply = reply.trim_start_matches("{now}").replace("{tag}", tag);
            for (index, piece) in reply.split("{pause}").enumerate() {
                if index > 0 {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                write.write_all(piece.as_bytes()).await.unwrap();
            }
        }
        seen
    });
    (port, task)
}
