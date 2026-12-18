//! What the transport logs in with, and the OAuth tokens kept in the
//! keychain between runs.

use std::time::Duration;

use crate::{CoreError, CoreResult, Secret, Timestamp};

/// What [`MailTransport`](crate::ports::MailTransport) logs in with. Built
/// fresh for each connection by
/// [`CredentialService`](crate::services::CredentialService): an access
/// token is short-lived.
///
/// `Debug` shows the kind only: [`Secret`] redacts itself.
#[derive(Clone, Debug)]
pub enum Credentials {
    /// A password or app password: IMAP `LOGIN`, SMTP `AUTH PLAIN`/`LOGIN`.
    Password(Secret),
    /// A current OAuth 2.0 access token: SASL `XOAUTH2` (Gmail, Outlook).
    OAuth2 {
        /// The bearer token.
        access_token: Secret,
    },
}

/// What a provider's token endpoint answered (RFC 6749 §5.1), from
/// [`Authenticator`](crate::ports::Authenticator).
#[derive(Clone, Debug)]
pub struct TokenResponse {
    /// The new access token.
    pub access_token: Secret,
    /// A new refresh token; providers may omit it on refresh, and then the
    /// old one stays valid.
    pub refresh_token: Option<Secret>,
    /// How long the access token is valid, if the provider said.
    pub expires_in: Option<Duration>,
}

/// The OAuth tokens of one account, stored as one keychain secret under the
/// account's [`SecretRef`](crate::model::SecretRef).
///
/// `Debug` shows only the expiry: [`Secret`] redacts itself.
#[derive(Clone, Debug)]
pub struct OAuthGrant {
    /// The current access token.
    pub access_token: Secret,
    /// The long-lived refresh token.
    pub refresh_token: Secret,
    /// When the access token expires.
    pub expires_at: Timestamp,
}

/// The first line of an encoded grant: a storage format, never change it;
/// add a new version instead.
const FORMAT_V1: &str = "pulse-oauth-v1";

impl OAuthGrant {
    /// Refresh this long before the access token expires, so a token never
    /// runs out in the middle of a connection's login.
    pub const REFRESH_MARGIN: Duration = Duration::from_secs(5 * 60);

    /// Assumed lifetime of an access token whose response had no
    /// `expires_in`. Short on purpose: refreshing early is harmless.
    pub const ASSUMED_LIFETIME: Duration = Duration::from_secs(10 * 60);

    /// The grant from a completed authorization. `Auth` if the provider
    /// sent no refresh token (offline access was not granted);
    /// `Validation` if a token has characters no provider uses.
    pub fn from_authorization(response: TokenResponse, now: Timestamp) -> CoreResult<Self> {
        let Some(refresh_token) = response.refresh_token else {
            return Err(CoreError::Auth(
                "the provider did not grant offline access".into(),
            ));
        };
        Self::checked(
            response.access_token,
            refresh_token,
            now,
            response.expires_in,
        )
    }

    /// The grant after a refresh: the new access token, and the new refresh
    /// token if the provider rotated it, else the old one.
    pub fn refreshed(self, response: TokenResponse, now: Timestamp) -> CoreResult<Self> {
        let refresh_token = response.refresh_token.unwrap_or(self.refresh_token);
        Self::checked(
            response.access_token,
            refresh_token,
            now,
            response.expires_in,
        )
    }

    /// Whether the access token expires within [`Self::REFRESH_MARGIN`].
    #[must_use]
    pub fn needs_refresh(&self, now: Timestamp) -> bool {
        now.plus(Self::REFRESH_MARGIN) >= self.expires_at
    }

    /// The keychain form: four lines (format, expiry in Unix milliseconds,
    /// refresh token, access token). Tokens never contain line breaks:
    /// [`Self::from_authorization`] and [`Self::refreshed`] check that.
    #[must_use]
    pub fn encode(&self) -> Secret {
        let mut bytes = Vec::with_capacity(
            FORMAT_V1.len()
                + 24
                + self.refresh_token.expose().len()
                + self.access_token.expose().len(),
        );
        bytes.extend_from_slice(FORMAT_V1.as_bytes());
        bytes.push(b'\n');
        bytes.extend_from_slice(self.expires_at.as_millis().to_string().as_bytes());
        bytes.push(b'\n');
        bytes.extend_from_slice(self.refresh_token.expose());
        bytes.push(b'\n');
        bytes.extend_from_slice(self.access_token.expose());
        Secret::new(bytes)
    }

    /// Reads [`Self::encode`]'s form. `Storage` if the secret is not a
    /// grant (the error never contains it).
    pub fn decode(secret: &Secret) -> CoreResult<Self> {
        let corrupt = || CoreError::Storage("the stored OAuth tokens are unreadable".into());
        let mut lines = secret.expose().split(|byte| *byte == b'\n');
        if lines.next() != Some(FORMAT_V1.as_bytes()) {
            return Err(corrupt());
        }
        let expires_at = lines
            .next()
            .and_then(|line| std::str::from_utf8(line).ok())
            .and_then(|text| text.parse::<i64>().ok())
            .ok_or_else(corrupt)?;
        let (Some(refresh), Some(access), None) = (lines.next(), lines.next(), lines.next()) else {
            return Err(corrupt());
        };
        if !is_token(refresh) || !is_token(access) {
            return Err(corrupt());
        }
        Ok(Self {
            access_token: Secret::new(access.to_vec()),
            refresh_token: Secret::new(refresh.to_vec()),
            expires_at: Timestamp::from_millis(expires_at),
        })
    }

    fn checked(
        access_token: Secret,
        refresh_token: Secret,
        now: Timestamp,
        expires_in: Option<Duration>,
    ) -> CoreResult<Self> {
        if !is_token(access_token.expose()) || !is_token(refresh_token.expose()) {
            return Err(CoreError::Validation(
                "the provider sent a malformed token".into(),
            ));
        }
        Ok(Self {
            access_token,
            refresh_token,
            expires_at: now.plus(expires_in.unwrap_or(Self::ASSUMED_LIFETIME)),
        })
    }
}

/// Printable ASCII without spaces: every token Google and Microsoft issue,
/// and nothing that could break the line-based keychain form.
fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|byte| (0x21..=0x7e).contains(byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(access: &str, refresh: Option<&str>, secs: u64) -> TokenResponse {
        TokenResponse {
            access_token: Secret::from(access.to_owned()),
            refresh_token: refresh.map(|token| Secret::from(token.to_owned())),
            expires_in: Some(Duration::from_secs(secs)),
        }
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_millis(seconds * 1_000)
    }

    #[test]
    fn authorization_needs_a_refresh_token() {
        let error = OAuthGrant::from_authorization(response("at", None, 3600), at(0));
        assert!(matches!(error, Err(CoreError::Auth(_))));
        let grant =
            OAuthGrant::from_authorization(response("at", Some("rt"), 3600), at(0)).unwrap();
        assert_eq!(grant.expires_at, at(3600));
    }

    #[test]
    fn refresh_keeps_the_old_refresh_token_unless_rotated() {
        let grant =
            OAuthGrant::from_authorization(response("at1", Some("rt1"), 3600), at(0)).unwrap();
        let kept = grant
            .clone()
            .refreshed(response("at2", None, 3600), at(10))
            .unwrap();
        assert_eq!(kept.refresh_token.expose(), b"rt1");
        assert_eq!(kept.access_token.expose(), b"at2");
        let rotated = grant
            .refreshed(response("at3", Some("rt2"), 3600), at(10))
            .unwrap();
        assert_eq!(rotated.refresh_token.expose(), b"rt2");
    }

    #[test]
    fn refresh_is_due_five_minutes_before_expiry() {
        let grant =
            OAuthGrant::from_authorization(response("at", Some("rt"), 3600), at(0)).unwrap();
        assert!(!grant.needs_refresh(at(3600 - 301)));
        assert!(grant.needs_refresh(at(3600 - 300)));
    }

    #[test]
    fn a_missing_lifetime_is_assumed_short() {
        let mut no_expiry = response("at", Some("rt"), 0);
        no_expiry.expires_in = None;
        let grant = OAuthGrant::from_authorization(no_expiry, at(0)).unwrap();
        assert_eq!(grant.expires_at, at(600));
    }

    /// The keychain form is a storage format: this pins it.
    #[test]
    fn encoding_is_stable_and_roundtrips() {
        let grant =
            OAuthGrant::from_authorization(response("ya29.a-b_c", Some("1//0d-x"), 3600), at(1))
                .unwrap();
        let encoded = grant.encode();
        assert_eq!(
            encoded.expose(),
            b"pulse-oauth-v1\n3601000\n1//0d-x\nya29.a-b_c"
        );
        let decoded = OAuthGrant::decode(&encoded).unwrap();
        assert_eq!(decoded.access_token.expose(), b"ya29.a-b_c");
        assert_eq!(decoded.refresh_token.expose(), b"1//0d-x");
        assert_eq!(decoded.expires_at, at(3601));
    }

    #[test]
    fn malformed_tokens_and_secrets_are_refused() {
        let error = OAuthGrant::from_authorization(response("a\nb", Some("rt"), 1), at(0));
        assert!(matches!(error, Err(CoreError::Validation(_))));
        for stored in [
            &b"password"[..],
            b"pulse-oauth-v1\nx\nrtqq\nat",
            b"pulse-oauth-v1\n1\nrtqq",
            b"pulse-oauth-v1\n1\nrtqq\nat\nextra",
        ] {
            let error = OAuthGrant::decode(&Secret::new(stored.to_vec())).unwrap_err();
            assert!(matches!(error, CoreError::Storage(_)));
            assert!(!error.to_string().contains("rtqq"), "{error}");
        }
    }

    #[test]
    fn debug_hides_every_token() {
        let grant =
            OAuthGrant::from_authorization(response("at-secret", Some("rt-secret"), 1), at(0))
                .unwrap();
        let credentials = Credentials::OAuth2 {
            access_token: grant.access_token.clone(),
        };
        for debug in [
            format!("{grant:?}"),
            format!("{credentials:?}"),
            format!("{:?}", response("at-secret", Some("rt-secret"), 1)),
        ] {
            assert!(
                !debug.contains("at-secret") && !debug.contains("rt-secret"),
                "{debug}"
            );
        }
    }
}
