//! Opening a TLS connection (implicit or STARTTLS) and logging in.

use async_imap::{Client, Session};
use pulse_core::model::{Credentials, Endpoint, Security};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use zeroize::Zeroizing;

use super::Stream;
use super::progress::Watched;
use crate::{EmailError, TransportConfig, tls};

/// The server name for SNI and the certificate check.
fn server_name(host: &str) -> Result<rustls::pki_types::ServerName<'static>, EmailError> {
    rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| EmailError::InvalidHost)
}

/// Connects and secures the connection. Returns the stream and whether the
/// server's greeting is still to be read (after STARTTLS it was read in
/// the clear, and the server sends none after the upgrade).
pub(crate) async fn open(
    endpoint: &Endpoint,
    config: &TransportConfig,
) -> Result<(TlsStream<TcpStream>, bool), EmailError> {
    let connector = TlsConnector::from(tls::client_config(&config.trust)?);
    let name = server_name(&endpoint.host)?;
    let connecting = async {
        let tcp = TcpStream::connect((endpoint.host.as_str(), endpoint.port))
            .await
            .map_err(|error| EmailError::from_io(&error))?;
        let (tcp, greeting_pending) = match endpoint.security {
            Security::Tls => (tcp, true),
            Security::StartTls => (start_tls(tcp).await?, false),
        };
        let stream = connector
            .connect(name, tcp)
            .await
            .map_err(|error| EmailError::from_io(&error))?;
        Ok((stream, greeting_pending))
    };
    tokio::time::timeout(config.connect_timeout, connecting)
        .await
        .map_err(|_| EmailError::Timeout)?
}

/// Connects, secures the connection and reads the greeting: whether an IMAP
/// server that Pulse can use is there.
pub(crate) async fn greet(endpoint: &Endpoint, config: &TransportConfig) -> Result<(), EmailError> {
    let (stream, greeting_pending) = open(endpoint, config).await?;
    if greeting_pending {
        // Watched for its nesting guard.
        let (stream, _progress) = Watched::new(stream);
        read_greeting(&mut Client::new(stream), config).await?;
    }
    Ok(())
}

async fn read_greeting<S: Stream>(
    client: &mut Client<S>,
    config: &TransportConfig,
) -> Result<(), EmailError> {
    tokio::time::timeout(config.command_timeout, client.read_response())
        .await
        .map_err(|_| EmailError::Timeout)?
        .map_err(|error| EmailError::from_io(&error))?
        .ok_or(EmailError::ConnectionLost)?;
    Ok(())
}

/// Reads the greeting and asks for STARTTLS in the clear. A server that
/// refuses is an error, never a plaintext session. Bytes the server sent
/// after its `OK` are dropped with the reader (no STARTTLS injection).
async fn start_tls(tcp: TcpStream) -> Result<TcpStream, EmailError> {
    // Watched for its nesting guard: the plaintext greeting is parsed too.
    let (tcp, _progress) = Watched::new(tcp);
    let mut client = Client::new(tcp);
    client
        .read_response()
        .await
        .map_err(|error| EmailError::from_io(&error))?
        .ok_or(EmailError::ConnectionLost)?;
    client
        .run_command_and_check_ok("STARTTLS", None)
        .await
        .map_err(|error| match error {
            async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_) => {
                EmailError::NoStartTls
            }
            other => EmailError::from_imap(&other),
        })?;
    Ok(client.into_inner().into_inner())
}

/// SASL XOAUTH2 (Google, Microsoft): the initial response once; an empty
/// line to the server's error challenge, so it can answer `NO`.
struct XOAuth2 {
    response: Option<Zeroizing<String>>,
}

impl async_imap::Authenticator for XOAuth2 {
    type Response = Zeroizing<String>;

    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        self.response.take().unwrap_or_default()
    }
}

/// Reads the greeting if it is pending, then logs in with a password
/// (`LOGIN`) or an access token (`AUTHENTICATE XOAUTH2`). A refusal is
/// `AuthFailed`, or `ServerBusy` when its code says to try later.
pub(crate) async fn log_in<S: Stream>(
    stream: S,
    greeting_pending: bool,
    login: &str,
    credentials: &Credentials,
) -> Result<Session<S>, EmailError> {
    let mut client = Client::new(stream);
    if greeting_pending {
        client
            .read_response()
            .await
            .map_err(|error| EmailError::from_io(&error))?
            .ok_or(EmailError::ConnectionLost)?;
    }
    let refused = |(error, _client): (async_imap::error::Error, Client<S>)| {
        EmailError::from_login_refusal(&error)
    };
    match credentials {
        Credentials::Password(password) => {
            let password = password
                .expose_text()
                .map_err(|_| EmailError::InvalidInput("the password is not text"))?;
            client.login(login, password).await.map_err(refused)
        }
        Credentials::OAuth2 { access_token } => {
            let token = access_token
                .expose_text()
                .map_err(|_| EmailError::InvalidInput("the token is not text"))?;
            let response = Zeroizing::new(format!("user={login}\x01auth=Bearer {token}\x01\x01"));
            client
                .authenticate(
                    "XOAUTH2",
                    XOAuth2 {
                        response: Some(response),
                    },
                )
                .await
                .map_err(refused)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TlsTrust;
    use crate::test_servers::{TestCertificate, imap_server, tls_listener};
    use pulse_core::Secret;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    fn endpoint(port: u16, security: Security) -> Endpoint {
        Endpoint {
            host: "localhost".into(),
            port,
            security,
        }
    }

    fn pinned(certificate: &TestCertificate) -> TransportConfig {
        TransportConfig {
            trust: TlsTrust::Pinned(certificate.sha256()),
            ..TransportConfig::default()
        }
    }

    /// A refused sign-in is `AuthFailed` (the user must act) unless its
    /// RFC 5530 code says the server is busy, as SMTP's 4xx are transient.
    #[tokio::test]
    async fn a_refused_login_is_classified_by_its_code() {
        let password = Credentials::Password(Secret::from("pw".to_owned()));
        let token = Credentials::OAuth2 {
            access_token: Secret::from("at".to_owned()),
        };
        let cases = [
            (
                &password,
                "LOGIN",
                "NO [AUTHENTICATIONFAILED] Invalid",
                "AuthFailed",
            ),
            (&password, "LOGIN", "NO Invalid credentials", "AuthFailed"),
            (&password, "LOGIN", "BAD [UNAVAILABLE] no", "AuthFailed"),
            (
                &password,
                "LOGIN",
                "NO [UNAVAILABLE] Try later",
                "ServerBusy",
            ),
            (&password, "LOGIN", "NO [INUSE] Busy", "ServerBusy"),
            (&token, "AUTHENTICATE", "NO [LIMIT] Too many", "ServerBusy"),
            (&token, "AUTHENTICATE", "NO [SERVERBUG] Oops", "ServerBusy"),
            (&token, "AUTHENTICATE", "NO [EXPIRED] Token", "AuthFailed"),
        ];
        for (credentials, command, reply, expected) in cases {
            let reply: &'static str = Box::leak(format!("{{tag}} {reply}\r\n").into_boxed_str());
            let (port, server) = imap_server("* OK ready\r\n", vec![(command, reply)], None).await;
            let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let error = log_in(tcp, true, "anna@pulse.example", credentials)
                .await
                .unwrap_err();
            assert_eq!(format!("{error:?}"), expected, "{reply}");
            server.await.unwrap();
        }
    }

    /// Looking for a server signs in nowhere and gives up on a silent one.
    #[tokio::test]
    async fn greeting_a_server_only_listens() {
        let certificate = TestCertificate::new();
        let mut config = pinned(&certificate);
        config.command_timeout = Duration::from_millis(200);
        for (greeting, there) in [("* OK ready\r\n", true), ("", false)] {
            let (listener, acceptor) = tls_listener(&certificate).await;
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let mut tls = acceptor.accept(tcp).await.unwrap();
                tls.write_all(greeting.as_bytes()).await.unwrap();
                let mut received = Vec::new();
                // A client that hangs up without a goodbye is an error here.
                let _ = tls.read_to_end(&mut received).await;
                received
            });
            let found = greet(&endpoint(port, Security::Tls), &config).await;
            assert_eq!(found.is_ok(), there, "{greeting:?}");
            assert!(server.await.unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn a_server_refusing_starttls_is_never_used_in_the_clear() {
        let (port, server) = imap_server(
            "* OK ready\r\n",
            vec![("STARTTLS", "{tag} BAD not supported\r\n")],
            None,
        )
        .await;
        let error = open(
            &endpoint(port, Security::StartTls),
            &pinned(&TestCertificate::new()),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, EmailError::NoStartTls), "{error:?}");
        server.await.unwrap();
    }

    /// STARTTLS, then the login over TLS without a second greeting.
    #[tokio::test]
    async fn starttls_upgrades_and_logs_in_without_a_second_greeting() {
        let certificate = TestCertificate::new();
        let acceptor = certificate.acceptor();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            tcp.write_all(b"* OK ready\r\n").await.unwrap();
            let mut line = String::new();
            let mut reader = BufReader::new(&mut tcp);
            reader.read_line(&mut line).await.unwrap();
            assert!(line.ends_with("STARTTLS\r\n"), "{line}");
            let tag = line.split(' ').next().unwrap().to_owned();
            tcp.write_all(format!("{tag} OK begin TLS\r\n").as_bytes())
                .await
                .unwrap();
            let tls = acceptor.accept(tcp).await.unwrap();
            let (read, mut write) = tokio::io::split(tls);
            let mut read = BufReader::new(read);
            let mut login = String::new();
            read.read_line(&mut login).await.unwrap();
            let tag = login.split(' ').next().unwrap().to_owned();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();
            login
        });
        let (stream, greeting_pending) =
            open(&endpoint(port, Security::StartTls), &pinned(&certificate))
                .await
                .unwrap();
        assert!(!greeting_pending);
        let credentials = Credentials::Password(Secret::from("pw".to_owned()));
        log_in(stream, greeting_pending, "anna@pulse.example", &credentials)
            .await
            .unwrap();
        assert!(server.await.unwrap().contains("LOGIN"));
    }
}
