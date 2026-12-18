//! The HTTP client for token endpoints.

use std::sync::Arc;
use std::time::Duration;

use crate::AuthError;

/// reqwest over rustls (aws-lc-rs) with the OS trust store. Redirects are
/// never followed: a token endpoint that redirects is misconfigured or
/// hijacked. `https_only` is false only in tests, whose endpoint is
/// `http://127.0.0.1`.
pub(crate) fn client(https_only: bool) -> Result<reqwest::Client, AuthError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(|_| AuthError::Protocol)?
        .with_no_client_auth();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        // Without a preconfigured config, reqwest's "no provider" build
        // panics at the first request.
        .use_preconfigured_tls(tls)
        .https_only(https_only)
        .build()
        .map_err(|_| AuthError::Protocol)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_production_client_builds() {
        super::client(true).unwrap();
    }
}
