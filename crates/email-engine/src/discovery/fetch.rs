//! Downloading the settings file of a domain, over verified HTTPS only: it
//! decides where the password goes.

use reqwest::{Client, StatusCode, redirect};

use super::prefer;
use crate::{TransportConfig, tls};

/// Real files have a few kilobytes.
const MAX_FILE_BYTES: usize = 64 * 1024;
/// A service may point to its hosting company's copy.
const MAX_REDIRECTS: usize = 3;

/// The settings file of `domain`, from the two places the format defines.
/// The address is left out of the query, though the format has a field for
/// it: the domain is all a server needs to know.
pub(super) async fn config_file(domain: &str, config: &TransportConfig) -> Option<String> {
    let client = client(config)?;
    let [own_host, well_known] = places(domain);
    prefer(download(&client, &own_host), download(&client, &well_known)).await
}

fn places(domain: &str) -> [String; 2] {
    [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
    ]
}

/// HTTPS with the trust of `config`; a redirect to plain HTTP fails.
fn client(config: &TransportConfig) -> Option<Client> {
    let tls = tls::client_config(&config.trust).ok()?;
    Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::limited(MAX_REDIRECTS))
        .referer(false)
        .timeout(config.connect_timeout)
        .use_preconfigured_tls(tls.as_ref().clone())
        .build()
        .ok()
}

/// `None` for anything but a small text answered with 200.
async fn download(client: &Client, url: &str) -> Option<String> {
    let mut response = client.get(url).send().await.ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut file = Vec::new();
    while let Some(piece) = response.chunk().await.ok()? {
        if file.len() + piece.len() > MAX_FILE_BYTES {
            return None;
        }
        file.extend_from_slice(&piece);
    }
    String::from_utf8(file).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TlsTrust;
    use crate::test_servers::{TestCertificate, tls_listener};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn trusting(certificate: &TestCertificate) -> TransportConfig {
        TransportConfig {
            trust: TlsTrust::Pinned(certificate.sha256()),
            ..TransportConfig::default()
        }
    }

    /// Serves `answer` once over HTTPS; returns what `config` downloads.
    async fn downloaded(answer: String, trusted: bool) -> Option<String> {
        let certificate = TestCertificate::new();
        let (listener, acceptor) = tls_listener(&certificate).await;
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let Ok(mut tls) = acceptor.accept(tcp).await else {
                return;
            };
            let mut request = [0_u8; 4096];
            let _ = tls.read(&mut request).await;
            let _ = tls.write_all(answer.as_bytes()).await;
            let _ = tls.shutdown().await;
        });
        let config = if trusted {
            trusting(&certificate)
        } else {
            trusting(&TestCertificate::new())
        };
        let client = client(&config).unwrap();
        download(&client, &format!("https://localhost:{port}/")).await
    }

    fn answer(head: &str, body: &str) -> String {
        let length = body.len();
        format!("HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
    }

    #[test]
    fn the_places_name_the_domain_and_nothing_else() {
        assert_eq!(
            places("pulse.example"),
            [
                "https://autoconfig.pulse.example/mail/config-v1.1.xml",
                "https://pulse.example/.well-known/autoconfig/mail/config-v1.1.xml",
            ]
        );
    }

    #[tokio::test]
    async fn a_small_file_is_downloaded() {
        let file = downloaded(answer("200 OK", "<clientConfig/>"), true).await;
        assert_eq!(file.as_deref(), Some("<clientConfig/>"));
    }

    /// Whoever can answer in the domain's place could collect the password.
    #[tokio::test]
    async fn an_untrusted_certificate_gives_nothing() {
        assert_eq!(downloaded(answer("200 OK", "x"), false).await, None);
    }

    #[tokio::test]
    async fn errors_and_huge_files_give_nothing() {
        let huge = "x".repeat(MAX_FILE_BYTES + 1);
        for answer in [answer("404 Not Found", "x"), answer("200 OK", &huge)] {
            assert_eq!(downloaded(answer.clone(), true).await, None, "{answer:.40}");
        }
    }

    /// Anyone on the way could change a file that comes over plain HTTP.
    #[tokio::test]
    async fn a_redirect_to_plain_http_is_not_followed() {
        let plain = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = plain.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut tcp, _) = plain.accept().await.unwrap();
            let mut request = [0_u8; 4096];
            let _ = tcp.read(&mut request).await;
            let file = answer("200 OK", "<clientConfig/>");
            let _ = tcp.write_all(file.as_bytes()).await;
        });
        let redirect = format!("302 Found\r\nLocation: http://127.0.0.1:{port}/");
        assert_eq!(downloaded(answer(&redirect, ""), true).await, None);
    }
}
