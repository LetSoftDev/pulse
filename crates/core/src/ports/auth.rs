//! OAuth 2.0 with the provider (spec §1 FR-01, ADR 0008).

use async_trait::async_trait;

use crate::model::{ProviderKind, TokenResponse};
use crate::{CoreResult, EmailAddress, Secret};

/// Obtains and refreshes OAuth tokens. Implemented by `pulse-auth`
/// (authorization code + PKCE in the system browser, loopback redirect) and
/// by `testing::FakeAuthenticator`.
///
/// Errors:
/// - `Auth`: the user denied access, the redirect was forged, or the
///   provider refused the code or the refresh token (revoked, expired). The
///   user must authorize again.
/// - `Network`: the token endpoint could not be reached; try again later.
/// - `Validation`: this build has no OAuth client for the provider (no
///   client id was configured), or the provider has no OAuth at all
///   (`Generic`).
#[async_trait]
pub trait Authenticator: Send + Sync {
    /// Runs the interactive authorization for `login_hint`'s account and
    /// returns the first tokens. Waits for the user, up to a few minutes.
    async fn authorize(
        &self,
        provider: ProviderKind,
        login_hint: &EmailAddress,
    ) -> CoreResult<TokenResponse>;
    /// Whether this build can sign in to `provider` with OAuth. `false`
    /// for `Generic`, and for a provider whose client this build was not
    /// given (Gmail also needs its client secret): such accounts use a
    /// password or an app password.
    fn supports(&self, provider: ProviderKind) -> bool;
    /// A new access token for `refresh_token`. No user interaction.
    async fn refresh(
        &self,
        provider: ProviderKind,
        refresh_token: &Secret,
    ) -> CoreResult<TokenResponse>;
}
