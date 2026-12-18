//! The error type returned by the core's public API and by every port.

use crate::address::AddressError;

/// What went wrong, grouped so the UI can show a clear message and action
/// (spec §7). Messages must never contain mail content or addresses.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// The mail server could not be reached or the connection broke.
    #[error("network error: {0}")]
    Network(String),
    /// The provider rejected the credentials.
    #[error("authentication failed: {0}")]
    Auth(String),
    /// Local storage failed (database, blob files, keychain).
    #[error("storage error: {0}")]
    Storage(String),
    /// The server answered in an unexpected way.
    #[error("protocol error: {0}")]
    Protocol(String),
    /// The request itself is invalid (bad address, impossible state change…).
    #[error("invalid request: {0}")]
    Validation(String),
    /// The requested item does not exist.
    #[error("not found: {0}")]
    NotFound(String),
}

impl CoreError {
    /// Whether the same call may succeed later without anyone acting: only
    /// `Network` (an unreachable server, a dropped connection, a timeout).
    /// Callers retry these with backoff and report the others.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(self, Self::Network(_))
    }
}

/// Result alias used throughout the core and its ports.
pub type CoreResult<T> = Result<T, CoreError>;

impl From<AddressError> for CoreError {
    fn from(error: AddressError) -> Self {
        Self::Validation(error.to_string())
    }
}

impl From<crate::model::InvalidTransition> for CoreError {
    fn from(error: crate::model::InvalidTransition) -> Self {
        Self::Validation(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_network_errors_are_transient() {
        assert!(CoreError::Network("timeout".into()).is_transient());
        for error in [
            CoreError::Auth(String::new()),
            CoreError::Storage(String::new()),
            CoreError::Protocol(String::new()),
            CoreError::Validation(String::new()),
            CoreError::NotFound(String::new()),
        ] {
            assert!(!error.is_transient(), "{error:?}");
        }
    }

    #[test]
    fn address_errors_become_validation_without_the_input() {
        let error = CoreError::from(AddressError::MissingAt);
        assert!(matches!(error, CoreError::Validation(_)));
        assert!(!error.to_string().contains("anna@pulse.example"));
    }
}
