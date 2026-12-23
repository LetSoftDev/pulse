//! [`Authenticator`] for Gmail and Outlook: authorization code + PKCE in
//! the system browser, loopback redirect, refresh with the refresh token.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use oauth2::basic::{BasicClient, BasicErrorResponse, BasicErrorResponseType, BasicTokenResponse};
use oauth2::{
    AsyncHttpClient, AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, HttpRequest,
    HttpResponse, PkceCodeChallenge, RedirectUrl, RefreshToken, RequestTokenError, Scope,
    TokenResponse as _, TokenUrl,
};
use pulse_core::model::{ProviderKind, TokenResponse};
use pulse_core::ports::Authenticator;
use pulse_core::{CoreResult, EmailAddress, Secret};

use crate::loopback::RedirectListener;
use crate::{AuthError, OAuthProvider, http};

/// Opens a URL for the user; [`crate::system_browser`] in production.
type OpenBrowser = Arc<dyn Fn(&str) -> std::io::Result<()> + Send + Sync>;
/// Finds the OAuth client of a provider; [`OAuthProvider::built_in`] in
/// production.
type Providers = Arc<dyn Fn(ProviderKind) -> Option<OAuthProvider> + Send + Sync>;

/// Signs in with the provider's own page in the user's browser; Pulse
/// never sees the password. Tokens go only to the caller, which stores them
/// in the keychain.
pub struct OAuthAuthenticator {
    http: reqwest::Client,
    open_browser: OpenBrowser,
    providers: Providers,
    sign_in_timeout: Duration,
}

impl OAuthAuthenticator {
    /// How long the user has to finish signing in.
    pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

    /// The production authenticator: built-in providers, the system
    /// browser, HTTPS only.
    pub fn new() -> CoreResult<Self> {
        Ok(Self {
            http: http::client(true)?,
            open_browser: Arc::new(crate::system_browser),
            providers: Arc::new(OAuthProvider::built_in),
            sign_in_timeout: Self::SIGN_IN_TIMEOUT,
        })
    }

    fn client_for(&self, kind: ProviderKind) -> Result<(OAuthProvider, Client), AuthError> {
        let provider = (self.providers)(kind).ok_or(AuthError::NoOAuth)?;
        let client_id = provider.client_id.clone().ok_or(AuthError::NotConfigured)?;
        let mut client = BasicClient::new(ClientId::new(client_id))
            .set_auth_uri(
                AuthUrl::new(provider.auth_url.clone()).map_err(|_| AuthError::NotConfigured)?,
            )
            .set_token_uri(
                TokenUrl::new(provider.token_url.clone()).map_err(|_| AuthError::NotConfigured)?,
            );
        if let Some(secret) = &provider.client_secret {
            client = client.set_client_secret(ClientSecret::new(secret.clone()));
        }
        Ok((provider, client))
    }

    async fn authorize_inner(
        &self,
        kind: ProviderKind,
        login_hint: &EmailAddress,
    ) -> Result<TokenResponse, AuthError> {
        let (provider, client) = self.client_for(kind)?;
        let listener = RedirectListener::bind().await?;
        let client = client.set_redirect_uri(
            RedirectUrl::new(listener.redirect_uri()).map_err(|_| AuthError::Protocol)?,
        );
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let mut request = client
            .authorize_url(CsrfToken::new_random)
            .set_pkce_challenge(challenge);
        for scope in &provider.scopes {
            request = request.add_scope(Scope::new(scope.clone()));
        }
        for (key, value) in &provider.extra_params {
            request = request.add_extra_param(key.clone(), value.clone());
        }
        let (url, state) = request
            .add_extra_param("login_hint", login_hint.as_str().to_owned())
            .url();
        // Starting a browser can take seconds.
        let open_browser = self.open_browser.clone();
        tokio::task::spawn_blocking(move || open_browser(url.as_str()))
            .await
            .unwrap_or_else(|_| Err(std::io::Error::other("the browser was not opened")))
            .map_err(AuthError::Browser)?;
        let code =
            tokio::time::timeout(self.sign_in_timeout, listener.wait_for_code(state.secret()))
                .await
                .map_err(|_| AuthError::Timeout)??;
        let token = client
            .exchange_code(AuthorizationCode::new(code))
            .set_pkce_verifier(verifier)
            .request_async(&TokenHttp(&self.http))
            .await
            .map_err(token_error)?;
        Ok(convert(&token))
    }

    async fn refresh_inner(
        &self,
        kind: ProviderKind,
        refresh_token: &Secret,
    ) -> Result<TokenResponse, AuthError> {
        let (_, client) = self.client_for(kind)?;
        let refresh_token = RefreshToken::new(
            refresh_token
                .expose_text()
                .map_err(|_| AuthError::InvalidGrant)?
                .to_owned(),
        );
        let token = client
            .exchange_refresh_token(&refresh_token)
            .request_async(&TokenHttp(&self.http))
            .await
            .map_err(token_error)?;
        Ok(convert(&token))
    }
}

/// The oauth2 client with auth and token URLs set.
type Client = BasicClient<
    oauth2::EndpointSet,
    oauth2::EndpointNotSet,
    oauth2::EndpointNotSet,
    oauth2::EndpointNotSet,
    oauth2::EndpointSet,
>;

fn convert(token: &BasicTokenResponse) -> TokenResponse {
    TokenResponse {
        access_token: Secret::from(token.access_token().secret().clone()),
        refresh_token: token
            .refresh_token()
            .map(|refresh| Secret::from(refresh.secret().clone())),
        expires_in: token.expires_in(),
    }
}

/// Why a token request got no answer worth reading. oauth2 drops the HTTP
/// status before it reports an error, so a 5xx is caught here, before
/// oauth2 tries to parse the body.
#[derive(Debug, thiserror::Error)]
enum TokenTransport {
    #[error("the token endpoint could not be reached")]
    Unreachable,
    #[error("the token endpoint had a server error")]
    ServerError,
}

/// The token endpoint's HTTP client: reqwest, with a 5xx answer turned
/// into a transport failure, so it is retried later like an unreachable
/// endpoint.
struct TokenHttp<'a>(&'a reqwest::Client);

impl<'c> AsyncHttpClient<'c> for TokenHttp<'_> {
    type Error = TokenTransport;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, TokenTransport>> + Send + 'c>>;

    fn call(&'c self, request: HttpRequest) -> Self::Future {
        Box::pin(async move {
            let response = self
                .0
                .call(request)
                .await
                .map_err(|_| TokenTransport::Unreachable)?;
            if response.status().is_server_error() {
                return Err(TokenTransport::ServerError);
            }
            Ok(response)
        })
    }
}

/// Maps a token-endpoint failure without keeping its text: the response
/// body is the provider's, and may echo what was sent.
fn token_error(error: RequestTokenError<TokenTransport, BasicErrorResponse>) -> AuthError {
    match error {
        RequestTokenError::ServerResponse(response) => match response.error() {
            BasicErrorResponseType::InvalidGrant => AuthError::InvalidGrant,
            BasicErrorResponseType::InvalidClient | BasicErrorResponseType::UnauthorizedClient => {
                AuthError::NotConfigured
            }
            // RFC 6749 §4.1.2.1 codes some providers also send from the
            // token endpoint: try again later.
            BasicErrorResponseType::Extension(code)
                if code == "temporarily_unavailable" || code == "server_error" =>
            {
                AuthError::Network
            }
            _ => AuthError::Protocol,
        },
        RequestTokenError::Request(_) => AuthError::Network,
        RequestTokenError::Parse(..) | RequestTokenError::Other(_) => AuthError::Protocol,
    }
}

#[async_trait]
impl Authenticator for OAuthAuthenticator {
    fn supports(&self, provider: ProviderKind) -> bool {
        (self.providers)(provider).is_some_and(|provider| provider.is_configured())
    }

    async fn authorize(
        &self,
        provider: ProviderKind,
        login_hint: &EmailAddress,
    ) -> CoreResult<TokenResponse> {
        Ok(self.authorize_inner(provider, login_hint).await?)
    }

    async fn refresh(
        &self,
        provider: ProviderKind,
        refresh_token: &Secret,
    ) -> CoreResult<TokenResponse> {
        Ok(self.refresh_inner(provider, refresh_token).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loopback::tests::browser_request;
    use pulse_core::CoreError;
    use pulse_core::testing::fixtures::addr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A token endpoint for one request: answers `status` and `json`, and
    /// returns the form it received.
    async fn token_endpoint(
        status: &'static str,
        json: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let mut received = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let read = tcp.read(&mut chunk).await.unwrap();
                received.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&received).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}",
                        json.len()
                    );
                    tcp.write_all(reply.as_bytes()).await.unwrap();
                    return body.to_owned();
                }
            }
        });
        (url, task)
    }

    /// A test provider whose token endpoint is `token_url`.
    fn provider(token_url: String, client_id: Option<&str>) -> OAuthProvider {
        OAuthProvider {
            auth_url: "https://auth.pulse.example/authorize".into(),
            token_url,
            scopes: vec!["https://mail.pulse.example/".into()],
            extra_params: vec![("access_type".into(), "offline".into())],
            client_id: client_id.map(str::to_owned),
            client_secret: None,
        }
    }

    /// The authenticator with a fake browser that follows the redirect
    /// with `state` (`None`: the real one) and code `the-code`.
    fn authenticator(provider: OAuthProvider, state: Option<&'static str>) -> OAuthAuthenticator {
        let open_browser: OpenBrowser = Arc::new(move |url: &str| {
            let url = oauth2::url::Url::parse(url).unwrap();
            let param = |name: &str| {
                url.query_pairs()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.into_owned())
            };
            assert_eq!(param("code_challenge_method").as_deref(), Some("S256"));
            assert_eq!(param("login_hint").as_deref(), Some("anna@pulse.example"));
            let redirect = oauth2::url::Url::parse(&param("redirect_uri").unwrap()).unwrap();
            assert_eq!(redirect.host_str(), Some("127.0.0.1"));
            let port = redirect.port().unwrap();
            let state = state.map_or_else(|| param("state").unwrap(), str::to_owned);
            tokio::spawn(async move {
                browser_request(
                    port,
                    &format!("GET /?state={state}&code=the-code HTTP/1.1\r\nHost: x\r\n\r\n"),
                )
                .await;
            });
            Ok(())
        });
        OAuthAuthenticator {
            http: http::client(false).unwrap(),
            open_browser,
            providers: Arc::new(move |_| Some(provider.clone())),
            sign_in_timeout: Duration::from_secs(5),
        }
    }

    #[tokio::test]
    async fn code_flow_with_pkce_returns_the_tokens() {
        let (url, endpoint) = token_endpoint(
            "200 OK",
            r#"{"access_token":"at-1","token_type":"Bearer","expires_in":3600,"refresh_token":"rt-1"}"#,
        )
        .await;
        let auth = authenticator(provider(url, Some("client-1")), None);
        let tokens = auth
            .authorize(ProviderKind::Gmail, &addr("anna@pulse.example"))
            .await
            .unwrap();
        assert_eq!(tokens.access_token.expose(), b"at-1");
        assert_eq!(tokens.refresh_token.unwrap().expose(), b"rt-1");
        assert_eq!(tokens.expires_in, Some(Duration::from_secs(3600)));
        let form = endpoint.await.unwrap();
        for field in [
            "grant_type=authorization_code",
            "code=the-code",
            "code_verifier=",
            "client_id=client-1",
        ] {
            assert!(form.contains(field), "{form}");
        }
        assert!(!form.contains("client_secret"), "{form}");
    }

    /// The listener answers a forged redirect with 400 and keeps waiting
    /// for the real one, which never comes here: the sign-in times out.
    #[tokio::test]
    async fn a_forged_redirect_is_refused() {
        let (url, _endpoint) = token_endpoint("200 OK", "{}").await;
        let mut auth = authenticator(provider(url, Some("client-1")), Some("forged"));
        auth.sign_in_timeout = Duration::from_millis(300);
        let error = auth
            .authorize(ProviderKind::Gmail, &addr("anna@pulse.example"))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Auth(_)), "{error:?}");
    }

    #[tokio::test]
    async fn refresh_maps_invalid_grant_to_auth() {
        let (url, endpoint) = token_endpoint(
            "400 Bad Request",
            r#"{"error":"invalid_grant","error_description":"Token has been revoked"}"#,
        )
        .await;
        let auth = authenticator(provider(url, Some("client-1")), None);
        let error = auth
            .refresh(ProviderKind::Gmail, &Secret::from("rt-1".to_owned()))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Auth(_)), "{error:?}");
        assert!(!error.to_string().contains("revoked"));
        let form = endpoint.await.unwrap();
        assert!(
            form.contains("grant_type=refresh_token") && form.contains("refresh_token=rt-1"),
            "{form}"
        );
    }

    #[tokio::test]
    async fn refresh_returns_no_refresh_token_when_none_is_rotated() {
        let (url, _endpoint) = token_endpoint(
            "200 OK",
            r#"{"access_token":"at-2","token_type":"Bearer","expires_in":3599}"#,
        )
        .await;
        let auth = authenticator(provider(url, Some("client-1")), None);
        let tokens = auth
            .refresh(ProviderKind::Gmail, &Secret::from("rt-1".to_owned()))
            .await
            .unwrap();
        assert_eq!(tokens.access_token.expose(), b"at-2");
        assert!(tokens.refresh_token.is_none());
    }

    #[tokio::test]
    async fn server_trouble_at_the_token_endpoint_is_transient() {
        for (status, body) in [
            ("503 Service Unavailable", "<html>down</html>"),
            ("500 Internal Server Error", ""),
            ("400 Bad Request", r#"{"error":"temporarily_unavailable"}"#),
        ] {
            let (url, _endpoint) = token_endpoint(status, body).await;
            let auth = authenticator(provider(url, Some("client-1")), None);
            let error = auth
                .refresh(ProviderKind::Gmail, &Secret::from("rt".to_owned()))
                .await
                .unwrap_err();
            assert!(error.is_transient(), "{status}: {error:?}");
        }
    }

    #[tokio::test]
    async fn an_unreachable_endpoint_is_a_network_error() {
        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/token", closed.local_addr().unwrap());
        drop(closed);
        let auth = authenticator(provider(url, Some("client-1")), None);
        let error = auth
            .refresh(ProviderKind::Gmail, &Secret::from("rt".to_owned()))
            .await
            .unwrap_err();
        assert!(error.is_transient(), "{error:?}");
    }

    #[tokio::test]
    async fn a_build_without_a_client_id_is_not_configured() {
        let auth = authenticator(provider("https://token.pulse.example/".into(), None), None);
        let error = auth
            .refresh(ProviderKind::Gmail, &Secret::from("rt".to_owned()))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Validation(_)), "{error:?}");
        assert!(!auth.supports(ProviderKind::Gmail));
        let production = OAuthAuthenticator::new().unwrap();
        assert!(!production.supports(ProviderKind::Generic));
        let error = production
            .refresh(ProviderKind::Generic, &Secret::from("rt".to_owned()))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Validation(_)), "{error:?}");
    }

    #[tokio::test]
    async fn no_redirect_times_out() {
        let (url, _endpoint) = token_endpoint("200 OK", "{}").await;
        let mut auth = authenticator(provider(url, Some("client-1")), None);
        auth.open_browser = Arc::new(|_| Ok(()));
        auth.sign_in_timeout = Duration::from_millis(100);
        let error = auth
            .authorize(ProviderKind::Gmail, &addr("anna@pulse.example"))
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Auth(_)), "{error:?}");
    }
}
