//! Opening an authenticated SMTP connection.

use std::hash::{Hash, Hasher};

use mail_send::{SmtpClient, SmtpClientBuilder};
use pulse_core::model::{Credentials, Endpoint, Security};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use zeroize::Zeroizing;

use super::classify;
use crate::{EmailError, TransportConfig, tls};

/// Text handed to `mail-send` (host, user, password or token), zeroized on
/// drop. `mail-send` still builds its AUTH line in a plain `String`
/// (README "Known limits").
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SmtpText(Zeroizing<String>);

impl SmtpText {
    fn new(text: &str) -> Self {
        Self(Zeroizing::new(text.to_owned()))
    }
}

impl AsRef<str> for SmtpText {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Hash for SmtpText {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_str().hash(state);
    }
}

/// Connects, upgrades to TLS and says hello, without signing in: whether an
/// SMTP server that Pulse can use is there.
pub(crate) async fn greet(endpoint: &Endpoint, config: &TransportConfig) -> Result<(), EmailError> {
    let connected = builder(endpoint, config)?.connect().await;
    connected.map_err(|error| classify::connect_error(&error))?;
    Ok(())
}

fn builder(
    endpoint: &Endpoint,
    config: &TransportConfig,
) -> Result<SmtpClientBuilder<SmtpText>, EmailError> {
    let tls = tls::client_config(&config.trust)?;
    let builder = SmtpClientBuilder::new_with_tls_connector(
        SmtpText::new(&endpoint.host),
        endpoint.port,
        TlsConnector::from(tls),
    )
    .implicit_tls(endpoint.security == Security::Tls)
    // Never the machine's name: it can identify the user (spec §7).
    .helo_host("[127.0.0.1]")
    // mail-send applies this to the whole connect: TCP, TLS, EHLO, AUTH.
    .timeout(config.connect_timeout);
    Ok(builder)
}

/// Greets, upgrades to TLS (never falls back to plaintext) and
/// authenticates, all within `connect_timeout`. Any failure here sent
/// nothing. The client then uses `command_timeout` per command.
pub(crate) async fn connect(
    endpoint: &Endpoint,
    login: &str,
    credentials: &Credentials,
    config: &TransportConfig,
) -> Result<SmtpClient<TlsStream<TcpStream>>, EmailError> {
    let user = SmtpText::new(login);
    let credentials = match credentials {
        Credentials::Password(password) => {
            let password = password
                .expose_text()
                .map_err(|_| EmailError::InvalidInput("the password is not text"))?;
            mail_send::Credentials::new(user, SmtpText::new(password))
        }
        Credentials::OAuth2 { access_token } => {
            let token = access_token
                .expose_text()
                .map_err(|_| EmailError::InvalidInput("the access token is not text"))?;
            mail_send::Credentials::new_xoauth2(user, SmtpText::new(token))
        }
    };
    let mut client = builder(endpoint, config)?
        .credentials(credentials)
        .connect()
        .await
        .map_err(|error| classify::connect_error(&error))?;
    client.timeout = config.command_timeout;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TlsTrust;
    use crate::test_servers::TestCertificate;
    use pulse_core::Secret;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    fn config(trust: TlsTrust) -> TransportConfig {
        TransportConfig {
            trust,
            ..TransportConfig::default()
        }
    }

    /// Looking for a server signs in nowhere: no credentials are at hand.
    #[tokio::test]
    async fn greeting_a_server_sends_only_the_hello() {
        let certificate = TestCertificate::new();
        let (port, server) = smtps_server(&certificate, "").await;
        let endpoint = Endpoint {
            host: "localhost".into(),
            port,
            security: Security::Tls,
        };
        let trusted = config(TlsTrust::Pinned(certificate.sha256()));
        greet(&endpoint, &trusted).await.unwrap();
        assert_eq!(server.await.unwrap(), ["EHLO [127.0.0.1]\r\n"]);
    }

    /// An SMTPS server that offers XOAUTH2, answers AUTH with
    /// `auth_reply` and records the lines it gets up to AUTH.
    async fn smtps_server(
        certificate: &TestCertificate,
        auth_reply: &'static str,
    ) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
        let acceptor = certificate.acceptor();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let Ok(tls) = acceptor.accept(tcp).await else {
                return Vec::new();
            };
            let (read, mut write) = tokio::io::split(tls);
            let mut read = BufReader::new(read);
            write.write_all(b"220 fake ESMTP\r\n").await.unwrap();
            let mut seen = Vec::new();
            loop {
                let mut line = String::new();
                // A client that hangs up without a goodbye is an error here.
                if read.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return seen;
                }
                seen.push(line.clone());
                let reply = match line.get(..4).unwrap_or("") {
                    "EHLO" => "250-fake\r\n250 AUTH PLAIN XOAUTH2\r\n",
                    "AUTH" => auth_reply,
                    _ => "500 unknown\r\n",
                };
                write.write_all(reply.as_bytes()).await.unwrap();
                if line.starts_with("AUTH") {
                    return seen;
                }
            }
        });
        (port, server)
    }

    fn endpoint(port: u16, security: Security) -> Endpoint {
        Endpoint {
            host: "localhost".into(),
            port,
            security,
        }
    }

    #[tokio::test]
    async fn implicit_tls_with_xoauth2_and_an_anonymous_ehlo() {
        let certificate = TestCertificate::new();
        let (port, server) = smtps_server(&certificate, "235 ok\r\n").await;
        let credentials = Credentials::OAuth2 {
            access_token: Secret::from("token-123".to_owned()),
        };
        let connected = connect(
            &endpoint(port, Security::Tls),
            "anna@pulse.example",
            &credentials,
            &config(TlsTrust::Pinned(certificate.sha256())),
        )
        .await;
        assert!(connected.is_ok());
        let seen = server.await.unwrap();
        assert_eq!(seen[0], "EHLO [127.0.0.1]\r\n");
        assert!(seen[1].starts_with("AUTH XOAUTH2 "), "{seen:?}");
    }

    #[tokio::test]
    async fn refused_credentials_are_auth_failed_and_busy_is_transient() {
        let certificate = TestCertificate::new();
        let credentials = Credentials::Password(Secret::from("pw".to_owned()));
        let trust = TlsTrust::Pinned(certificate.sha256());
        let (port, _server) = smtps_server(&certificate, "535 5.7.8 bad credentials\r\n").await;
        let error = connect(
            &endpoint(port, Security::Tls),
            "anna",
            &credentials,
            &config(trust.clone()),
        )
        .await
        .err()
        .unwrap();
        assert!(matches!(error, EmailError::AuthFailed), "{error:?}");
        let (port, _server) = smtps_server(&certificate, "454 4.7.0 try later\r\n").await;
        let error = connect(
            &endpoint(port, Security::Tls),
            "anna",
            &credentials,
            &config(trust),
        )
        .await
        .err()
        .unwrap();
        assert!(matches!(error, EmailError::ServerBusy), "{error:?}");
    }

    #[tokio::test]
    async fn an_untrusted_certificate_is_final() {
        let certificate = TestCertificate::new();
        let (port, _server) = smtps_server(&certificate, "235 ok\r\n").await;
        let credentials = Credentials::Password(Secret::from("pw".to_owned()));
        let error = connect(
            &endpoint(port, Security::Tls),
            "anna",
            &credentials,
            &config(TlsTrust::Pinned([0; 32])),
        )
        .await
        .err()
        .unwrap();
        assert!(
            matches!(error, EmailError::UntrustedCertificate),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn a_server_without_starttls_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            tcp.write_all(b"220 fake\r\n").await.unwrap();
            let mut buffer = [0_u8; 256];
            let _ = tcp.read(&mut buffer).await;
            tcp.write_all(b"250 fake\r\n").await.unwrap();
            let _ = tcp.read(&mut buffer).await;
        });
        let credentials = Credentials::Password(Secret::from("pw".to_owned()));
        let error = connect(
            &endpoint(port, Security::StartTls),
            "anna",
            &credentials,
            &config(TlsTrust::Pinned([0; 32])),
        )
        .await
        .err()
        .unwrap();
        assert!(matches!(error, EmailError::NoStartTls), "{error:?}");
    }
}
