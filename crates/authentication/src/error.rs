//! Errors of `pulse-auth`, and how they reach the UI.

use pulse_core::CoreError;

/// What went wrong with the keychain or a sign-in. Variants carry no
/// secret, address or server text: keyring errors can contain the secret
/// bytes and token-endpoint errors the provider's description, so neither
/// is ever kept.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// The user or the system refused Pulse access to the keychain.
    #[error("keychain access was denied")]
    KeychainDenied,
    /// Any other keychain failure.
    #[error("the keychain failed")]
    Keychain,
    /// The store was closed (`SecretStore::close`): a wipe is deleting
    /// Pulse's entries and no new one may be written.
    #[error("the keychain is closed to new entries")]
    KeychainClosed,
    /// This build has no OAuth client id for the provider.
    #[error("sign-in with this provider is not configured in this build")]
    NotConfigured,
    /// The provider has no OAuth sign-in (`Generic`).
    #[error("this provider does not use OAuth sign-in")]
    NoOAuth,
    /// The system browser could not be opened.
    #[error("the browser could not be opened")]
    Browser(#[source] std::io::Error),
    /// The loopback listener could not be opened or failed.
    #[error("the sign-in listener failed")]
    Listener(#[source] std::io::Error),
    /// No redirect arrived in time.
    #[error("the sign-in was not completed in time")]
    Timeout,
    /// The redirect's `state` was not this request's: a forged redirect.
    #[error("the sign-in redirect did not match this request")]
    StateMismatch,
    /// The user denied access, or the provider reported an error.
    #[error("the sign-in was cancelled or denied")]
    Denied,
    /// The redirect had no code.
    #[error("the sign-in redirect was malformed")]
    BadRedirect,
    /// The provider refused the code or refresh token (`invalid_grant`):
    /// expired, revoked or already used.
    #[error("the provider refused the sign-in grant")]
    InvalidGrant,
    /// The token endpoint could not be reached.
    #[error("the provider could not be reached")]
    Network,
    /// The token endpoint answered something unexpected.
    #[error("the provider answered something unexpected")]
    Protocol,
    /// A blocking keychain call panicked or was cancelled.
    #[error("a background task failed")]
    Task,
}

impl From<AuthError> for CoreError {
    fn from(error: AuthError) -> Self {
        let message = error.to_string();
        match error {
            AuthError::KeychainDenied
            | AuthError::Keychain
            | AuthError::KeychainClosed
            | AuthError::Task => Self::Storage(message),
            AuthError::NotConfigured | AuthError::NoOAuth | AuthError::Browser(_) => {
                Self::Validation(message)
            }
            AuthError::Timeout
            | AuthError::StateMismatch
            | AuthError::Denied
            | AuthError::BadRedirect
            | AuthError::InvalidGrant => Self::Auth(message),
            AuthError::Network | AuthError::Listener(_) => Self::Network(message),
            AuthError::Protocol => Self::Protocol(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_tell_the_ui_what_to_do() {
        assert!(matches!(
            CoreError::from(AuthError::KeychainDenied),
            CoreError::Storage(_)
        ));
        assert!(matches!(
            CoreError::from(AuthError::NotConfigured),
            CoreError::Validation(_)
        ));
        assert!(matches!(
            CoreError::from(AuthError::InvalidGrant),
            CoreError::Auth(_)
        ));
        assert!(matches!(
            CoreError::from(AuthError::StateMismatch),
            CoreError::Auth(_)
        ));
        assert!(matches!(
            CoreError::from(AuthError::Network),
            CoreError::Network(_)
        ));
        assert!(CoreError::from(AuthError::Network).is_transient());
        assert!(!CoreError::from(AuthError::InvalidGrant).is_transient());
    }
}
