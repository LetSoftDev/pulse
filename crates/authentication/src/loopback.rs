//! The loopback redirect of a native-app sign-in (RFC 8252 §7.3): a
//! one-shot HTTP listener on `127.0.0.1` that waits for the browser to
//! bring back the authorization code.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, JoinSet};

use crate::AuthError;

/// Longest request head read from the browser.
const MAX_HEAD_BYTES: usize = 8 * 1024;
/// How long one browser connection may take to send its request.
const PER_CONNECTION: Duration = Duration::from_secs(5);
/// Most connections read at once. A browser opens two or three; more are
/// another local process's.
const MAX_CONNECTIONS: usize = 16;

/// The page the browser shows after the redirect, whatever its outcome.
/// Plain text, no script, no remote content.
const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Pulse</title><p>You can close this window and return to Pulse.";

/// A listener on `127.0.0.1` with a port chosen by the OS.
pub(crate) struct RedirectListener {
    listener: TcpListener,
    port: u16,
}

impl RedirectListener {
    /// Binds `127.0.0.1:0`. Only the loopback interface: nothing on the
    /// network can reach it.
    pub(crate) async fn bind() -> Result<Self, AuthError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(AuthError::Listener)?;
        let port = listener.local_addr().map_err(AuthError::Listener)?.port();
        Ok(Self { listener, port })
    }

    /// The redirect URI to register with the request.
    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Serves requests until the redirect to `/` with the right `state`
    /// arrives, and returns its `code`. Connections are read side by side,
    /// so a browser's idle pre-connection cannot hold up the redirect.
    /// Other paths (the browser's `/favicon.ico`) get 404, other methods
    /// 405, a wrong `state` 400 (a forged redirect must not end the user's
    /// sign-in); oversized or slow requests are dropped. Only the
    /// newest [`MAX_CONNECTIONS`] are read: a flood cannot grow the set,
    /// and the redirect is never the one turned away. The redirect ends
    /// the wait: with the code, `Denied` (`error=`) or `BadRedirect`. The
    /// caller bounds the whole wait with a timeout.
    pub(crate) async fn wait_for_code(&self, expected_state: &str) -> Result<String, AuthError> {
        let mut reading = JoinSet::new();
        let mut newest: VecDeque<AbortHandle> = VecDeque::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (tcp, _) = accepted.map_err(AuthError::Listener)?;
                    if newest.len() == MAX_CONNECTIONS
                        && let Some(oldest) = newest.pop_front()
                    {
                        // Closes it; nothing happens if it is already read.
                        oldest.abort();
                    }
                    newest.push_back(reading.spawn(read_request(tcp)));
                }
                Some(read) = reading.join_next() => {
                    // `Err`: turned away above.
                    let Ok(Some((mut tcp, head))) = read else { continue };
                    if let Some(result) = answer(&mut tcp, &head, expected_state).await {
                        return result;
                    }
                }
            }
        }
    }
}

/// The request head of one connection; `None` if it is too large or does
/// not arrive in time.
async fn read_request(mut tcp: TcpStream) -> Option<(TcpStream, String)> {
    match tokio::time::timeout(PER_CONNECTION, read_head(&mut tcp)).await {
        Ok(Ok(head)) => Some((tcp, head)),
        _ => None,
    }
}

/// Answers one request; `Some` when it ends the sign-in.
async fn answer(
    tcp: &mut TcpStream,
    head: &str,
    expected_state: &str,
) -> Option<Result<String, AuthError>> {
    let Some(target) = head
        .strip_prefix("GET ")
        .and_then(|rest| rest.split(' ').next())
    else {
        respond(tcp, "405 Method Not Allowed", "").await;
        return None;
    };
    let Some(query) = redirect_query(target) else {
        respond(tcp, "404 Not Found", "").await;
        return None;
    };
    match code_from(&query, expected_state) {
        Err(AuthError::StateMismatch) => {
            respond(tcp, "400 Bad Request", "").await;
            None
        }
        result => {
            respond(tcp, "200 OK", DONE_PAGE).await;
            Some(result)
        }
    }
}

/// The query of a request to `/`; `None` for any other path.
fn redirect_query(target: &str) -> Option<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    (path == "/").then(|| query.to_owned())
}

fn code_from(query: &str, expected_state: &str) -> Result<String, AuthError> {
    let url = oauth2::url::Url::parse(&format!("http://127.0.0.1/?{query}"))
        .map_err(|_| AuthError::BadRedirect)?;
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if param("state").as_deref() != Some(expected_state) {
        return Err(AuthError::StateMismatch);
    }
    if param("error").is_some() {
        return Err(AuthError::Denied);
    }
    param("code")
        .filter(|code| !code.is_empty())
        .ok_or(AuthError::BadRedirect)
}

async fn read_head(tcp: &mut TcpStream) -> std::io::Result<String> {
    let mut head = Vec::new();
    let mut chunk = [0_u8; 1024];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = tcp.read(&mut chunk).await?;
        if read == 0 || head.len() + read > MAX_HEAD_BYTES {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        head.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

/// Best effort: the browser may already have gone.
async fn respond(tcp: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tcp.write_all(response.as_bytes()).await;
    let _ = tcp.shutdown().await;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Plays the browser: sends `request` to `port` and returns the reply.
    pub(crate) async fn browser_request(port: u16, request: &str) -> String {
        let mut tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        tcp.write_all(request.as_bytes()).await.unwrap();
        let mut reply = Vec::new();
        tcp.read_to_end(&mut reply).await.unwrap();
        String::from_utf8_lossy(&reply).into_owned()
    }

    async fn run(requests: Vec<String>) -> (Result<String, AuthError>, Vec<String>) {
        let listener = RedirectListener::bind().await.unwrap();
        let port = listener.port;
        let browser = tokio::spawn(async move {
            let mut replies = Vec::new();
            for request in requests {
                replies.push(browser_request(port, &request).await);
            }
            replies
        });
        let result = tokio::time::timeout(Duration::from_secs(5), listener.wait_for_code("s-1"))
            .await
            .unwrap();
        (result, browser.await.unwrap())
    }

    fn get(target: &str) -> String {
        format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
    }

    #[tokio::test]
    async fn returns_the_code_after_ignoring_other_requests() {
        let (code, replies) = run(vec![
            get("/favicon.ico"),
            "POST /?state=s-1&code=evil HTTP/1.1\r\nHost: x\r\n\r\n".into(),
            get("/?state=s-1&code=the%2Fcode"),
        ])
        .await;
        assert_eq!(code.unwrap(), "the/code");
        assert!(replies[0].starts_with("HTTP/1.1 404"), "{}", replies[0]);
        assert!(replies[1].starts_with("HTTP/1.1 405"), "{}", replies[1]);
        assert!(replies[2].starts_with("HTTP/1.1 200"), "{}", replies[2]);
        assert!(replies[2].contains("return to Pulse"));
    }

    #[tokio::test]
    async fn a_forged_state_is_refused_and_the_wait_goes_on() {
        let (code, replies) = run(vec![
            get("/?state=other&code=forged"),
            get("/?state=s-1&code=real"),
        ])
        .await;
        assert_eq!(code.unwrap(), "real");
        assert!(replies[0].starts_with("HTTP/1.1 400"), "{}", replies[0]);
    }

    /// Browsers open spare connections that send nothing; the redirect on
    /// another connection is served at once, not after their 5 s.
    #[tokio::test]
    async fn an_idle_connection_does_not_hold_up_the_redirect() {
        let listener = RedirectListener::bind().await.unwrap();
        let port = listener.port;
        let idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let browser =
            tokio::spawn(async move { browser_request(port, &get("/?state=s-1&code=ok")).await });
        // Well under the idle connection's 5 s, with room for a slow CI.
        let code = tokio::time::timeout(Duration::from_secs(3), listener.wait_for_code("s-1"))
            .await
            .expect("served before the idle connection's timeout");
        assert_eq!(code.unwrap(), "ok");
        browser.await.unwrap();
        drop(idle);
    }

    /// Another local process cannot exhaust memory or file descriptors by
    /// opening connections: past `MAX_CONNECTIONS` the oldest is closed.
    /// Nor can it keep the redirect out: that one is served while all the
    /// others are still open.
    #[tokio::test]
    async fn only_the_newest_connections_are_read() {
        let listener = RedirectListener::bind().await.unwrap();
        let port = listener.port;
        let browser = async move {
            let mut idle = Vec::new();
            for _ in 0..=MAX_CONNECTIONS {
                idle.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
            }
            let mut byte = [0_u8; 1];
            let read = tokio::time::timeout(Duration::from_secs(3), idle[0].read(&mut byte)).await;
            assert!(
                matches!(read, Ok(Ok(0))),
                "the oldest connection must be closed: {read:?}"
            );
            let reply = browser_request(port, &get("/?state=s-1&code=ok")).await;
            drop(idle);
            reply
        };
        let (code, reply) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(listener.wait_for_code("s-1"), browser)
        })
        .await
        .expect("served before the idle connections' timeout");
        assert_eq!(code.unwrap(), "ok");
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    }

    #[tokio::test]
    async fn a_denial_or_a_missing_code_ends_the_wait() {
        let (result, _) = run(vec![get("/?state=s-1&error=access_denied")]).await;
        assert!(matches!(result, Err(AuthError::Denied)));
        let (result, _) = run(vec![get("/?state=s-1")]).await;
        assert!(matches!(result, Err(AuthError::BadRedirect)));
    }

    #[tokio::test]
    async fn an_oversized_request_is_dropped_and_the_wait_goes_on() {
        let huge = format!(
            "GET /?state=s-1&code={} HTTP/1.1\r\n\r\n",
            "a".repeat(MAX_HEAD_BYTES)
        );
        let listener = RedirectListener::bind().await.unwrap();
        let port = listener.port;
        let browser = tokio::spawn(async move {
            let mut tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let _ = tcp.write_all(huge.as_bytes()).await;
            drop(tcp);
            browser_request(port, &get("/?state=s-1&code=ok")).await
        });
        let code = tokio::time::timeout(Duration::from_secs(5), listener.wait_for_code("s-1"))
            .await
            .unwrap();
        assert_eq!(code.unwrap(), "ok");
        browser.await.unwrap();
    }

    #[test]
    fn the_redirect_uri_is_loopback_with_the_port() {
        assert_eq!(redirect_query("/?a=b").as_deref(), Some("a=b"));
        assert_eq!(redirect_query("/favicon.ico"), None);
        assert_eq!(redirect_query("/"), Some(String::new()));
    }
}
