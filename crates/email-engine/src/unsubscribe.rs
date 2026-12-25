//! The one-click request that ends a newsletter (RFC 8058, ADR 0020). The
//! host is the choice of whoever sent the mail, so what may be contacted
//! is narrow, and the request says nothing about the user.

use std::error::Error;
use std::io;
use std::time::Duration;

use async_trait::async_trait;
use pulse_core::model::UnsubscribeLink;
use pulse_core::ports::Unsubscriber;
use pulse_core::{CoreError, CoreResult};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Url, redirect};

use crate::{TransportConfig, tls};

/// The longest the whole request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Sends unsubscribe requests. Holds no connection.
#[derive(Clone, Debug)]
pub struct UnsubscribeClient {
    config: TransportConfig,
}

impl UnsubscribeClient {
    /// A client that trusts what `config` trusts.
    #[must_use]
    pub const fn new(config: TransportConfig) -> Self {
        Self { config }
    }
}

#[async_trait]
impl Unsubscriber for UnsubscribeClient {
    fn check(&self, link: &str) -> Option<UnsubscribeLink> {
        let url = Url::parse(link).ok()?;
        // Every host is a name in ASCII by now, or an IP address.
        let host = url.domain().filter(|host| is_public_name(host))?;
        let plain = url.username().is_empty() && url.password().is_none();
        let usual = url.scheme() == "https" && url.port().is_none();
        (plain && usual).then(|| UnsubscribeLink {
            host: host.to_owned(),
            url: url.to_string(),
        })
    }

    async fn unsubscribe(&self, link: &UnsubscribeLink) -> CoreResult<()> {
        let link = self
            .check(&link.url)
            .ok_or_else(|| CoreError::Validation("not an unsubscribe address".into()))?;
        let outcome = post(&client(&self.config, REQUEST_TIMEOUT)?, &link.url).await;
        tracing::info!(accepted = outcome.is_ok(), "unsubscribe request sent");
        outcome
    }
}

/// The ends of names that only this computer or the local network knows.
const LOCAL_NAMES: [&str; 4] = [".localhost", ".local", ".internal", ".home.arpa"];

/// Whether `host` can be a server on the internet: not this computer, and
/// not a name of the local network (`router`, `nas.local`).
fn is_public_name(host: &str) -> bool {
    let local = LOCAL_NAMES.iter().any(|end| host.ends_with(end));
    host.contains('.') && !host.ends_with('.') && !local
}

/// HTTPS with the trust of `config`. No cookies, no referrer, and no
/// redirects: the user agreed to one host.
fn client(config: &TransportConfig, timeout: Duration) -> CoreResult<Client> {
    let tls = tls::client_config(&config.trust)?;
    Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .referer(false)
        .timeout(timeout)
        .use_preconfigured_tls(tls.as_ref().clone())
        .build()
        .map_err(|_| CoreError::Network("a secure connection could not be set up".into()))
}

/// The request itself. The answer's body is not read.
async fn post(client: &Client, url: &str) -> CoreResult<()> {
    let answer = client
        .post(url)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("List-Unsubscribe=One-Click")
        .send()
        .await
        .map_err(|error| failure(&error))?;
    if answer.status().is_success() {
        Ok(())
    } else {
        Err(CoreError::Protocol(
            "the sender's server refused the request".into(),
        ))
    }
}

/// Fixed text only: the error's own names the address.
fn failure(error: &reqwest::Error) -> CoreError {
    let mut cause: Option<&(dyn Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(rustls::Error::InvalidCertificate(_)) = error.downcast_ref() {
            return CoreError::Protocol(
                "the certificate of the sender's server is not trusted".into(),
            );
        }
        // An I/O error's `source` passes over the error it wraps.
        let wrapped = error.downcast_ref().and_then(io::Error::get_ref);
        cause = match wrapped {
            Some(wrapped) => Some(wrapped),
            None => error.source(),
        };
    }
    CoreError::Network("the sender's server did not answer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TlsTrust;
    use crate::test_servers::{TestCertificate, tls_listener};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::task::JoinHandle;

    fn checked(link: &str) -> Option<UnsubscribeLink> {
        UnsubscribeClient::new(TransportConfig::default()).check(link)
    }

    /// A server that answers one request with `head`, or never; it gives
    /// back what it was asked. `None`: the handshake did not finish.
    async fn server(
        certificate: &TestCertificate,
        head: Option<&'static str>,
    ) -> (String, JoinHandle<Option<String>>) {
        let (listener, acceptor) = tls_listener(certificate).await;
        let port = listener.local_addr().unwrap().port();
        let asked = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.ok()?;
            let mut request = String::new();
            while !request.ends_with("One-Click") {
                let mut piece = [0_u8; 1024];
                let read = tls.read(&mut piece).await.unwrap();
                request.push_str(std::str::from_utf8(&piece[..read]).unwrap());
            }
            let Some(head) = head else {
                tokio::time::sleep(Duration::from_secs(60)).await;
                return None;
            };
            let answer = format!("HTTP/1.1 {head}\r\nContent-Length: 0\r\n\r\n");
            tls.write_all(answer.as_bytes()).await.unwrap();
            tls.shutdown().await.ok();
            Some(request)
        });
        (format!("https://localhost:{port}/u?code=17"), asked)
    }

    fn client_trusting(certificate: &TestCertificate, timeout: Duration) -> Client {
        let config = TransportConfig {
            trust: TlsTrust::Pinned(certificate.sha256()),
            ..TransportConfig::default()
        };
        client(&config, timeout).unwrap()
    }

    #[test]
    fn an_ordinary_address_is_accepted_with_its_host() {
        let link = checked("https://news.shop.example/u?code=17").unwrap();
        assert_eq!(link.host, "news.shop.example");
        assert_eq!(link.url, "https://news.shop.example/u?code=17");
        assert!(checked("https://shop.example:443/").is_some());
        // As mail_parser hands it over: the scheme in capitals.
        assert!(checked("HTTPS://SHOP.example/").is_some());
    }

    /// A Cyrillic `а` must not pass for a Latin one.
    #[test]
    fn look_alike_letters_are_shown_as_ascii() {
        let link = checked("https://p\u{430}y.example/").unwrap();
        assert_eq!(link.host, "xn--py-7kc.example");
        assert!(link.url.is_ascii());
    }

    #[test]
    fn anything_else_is_refused() {
        for link in [
            "http://shop.example/",
            "ftp://shop.example/",
            "javascript:alert(1)",
            "https://shop.example:8443/",
            "https://127.0.0.1/",
            "https://127.1/",
            "https://2130706433/",
            "https://[::1]/",
            "https://localhost/",
            "https://LOCALHOST/",
            "https://a.localhost/",
            "https://shop.example./",
            "https://router/",
            "https://nas.local/",
            "https://wiki.INTERNAL/",
            "https://router.home.arpa/",
            "https://user@shop.example/",
            "https://:secret@shop.example/",
            "https://bank.example@shop.example/",
            "https://",
            "",
        ] {
            assert_eq!(checked(link), None, "{link}");
        }
    }

    #[tokio::test]
    async fn an_address_that_was_not_checked_is_not_contacted() {
        let link = UnsubscribeLink {
            url: "https://127.0.0.1/".into(),
            host: "shop.example".into(),
        };
        let client = UnsubscribeClient::new(TransportConfig::default());
        let outcome = client.unsubscribe(&link).await;
        assert!(matches!(outcome, Err(CoreError::Validation(_))));
    }

    #[tokio::test]
    async fn the_request_is_the_one_of_the_rfc_and_says_nothing_else() {
        let certificate = TestCertificate::new();
        let (url, asked) = server(&certificate, Some("202 Accepted")).await;
        let client = client_trusting(&certificate, REQUEST_TIMEOUT);
        post(&client, &url).await.unwrap();

        let request = asked.await.unwrap().unwrap().to_lowercase();
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("post /u?code=17 http/1.1\r\n"), "{head}");
        assert!(head.contains("content-type: application/x-www-form-urlencoded"));
        assert_eq!(body, "list-unsubscribe=one-click");
        for header in ["cookie", "authorization", "referer", "origin", "user-agent"] {
            assert!(!head.contains(&format!("\r\n{header}:")), "{head}");
        }
    }

    #[tokio::test]
    async fn a_refusal_and_a_redirect_are_not_success() {
        for head in [
            "404 Not Found",
            "500 Oops",
            // Would lead to a host the user did not see.
            "302 Found\r\nLocation: https://other.example/",
            "307 Temporary Redirect\r\nLocation: https://other.example/",
        ] {
            let certificate = TestCertificate::new();
            let (url, _asked) = server(&certificate, Some(head)).await;
            let client = client_trusting(&certificate, REQUEST_TIMEOUT);
            let outcome = post(&client, &url).await;
            assert!(matches!(outcome, Err(CoreError::Protocol(_))), "{head}");
        }
    }

    #[tokio::test]
    async fn an_untrusted_server_gets_no_request() {
        let (url, asked) = server(&TestCertificate::new(), Some("200 OK")).await;
        let client = client_trusting(&TestCertificate::new(), REQUEST_TIMEOUT);
        let outcome = post(&client, &url).await;
        assert!(
            matches!(outcome, Err(CoreError::Protocol(_))),
            "{outcome:?}"
        );
        assert_eq!(asked.await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_silent_server_is_given_up_on() {
        let certificate = TestCertificate::new();
        let (url, asked) = server(&certificate, None).await;
        let client = client_trusting(&certificate, Duration::from_millis(300));
        let outcome = post(&client, &url).await;
        assert!(matches!(outcome, Err(CoreError::Network(_))), "{outcome:?}");
        asked.abort();
    }

    /// Errors end up in the log: they must not name the address.
    #[tokio::test]
    async fn an_error_does_not_name_the_address() {
        let config = TransportConfig::default();
        let client = client(&config, REQUEST_TIMEOUT).unwrap();
        // Nothing listens on port 1.
        let outcome = post(&client, "https://localhost:1/u?code=17").await;
        let shown = format!("{:?}", outcome.unwrap_err());
        assert!(
            !shown.contains("localhost") && !shown.contains("17"),
            "{shown}"
        );
    }
}
