//! Secret bytes: passwords, OAuth tokens, the master key.

use std::fmt;

use zeroize::Zeroizing;

use crate::{CoreError, CoreResult};

/// A secret held in memory: a password, an OAuth token set or a key
/// (spec §6, `docs/ENGINEERING.md` §2).
///
/// The bytes are zeroized when the value is dropped. `Debug` prints
/// `Secret([redacted])` and there is no `Display`, so a secret cannot reach
/// a log or an error message by accident. Read it with [`Secret::expose`]
/// only where it is handed to the keychain or the server.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    /// Wraps bytes without copying them.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The secret bytes. Never pass them to logging.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// The secret as text (passwords and tokens are UTF-8).
    /// `Validation` if it is not UTF-8; the error does not contain it.
    pub fn expose_text(&self) -> CoreResult<&str> {
        std::str::from_utf8(&self.0)
            .map_err(|_| CoreError::Validation("the secret is not text".into()))
    }

    /// Whether the secret is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<Vec<u8>> for Secret {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl From<String> for Secret {
    /// Takes the string's buffer without copying it.
    fn from(text: String) -> Self {
        Self::new(text.into_bytes())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_bytes() {
        let secret = Secret::from("hunter2".to_owned());
        assert_eq!(format!("{secret:?}"), "Secret([redacted])");
        assert_eq!(
            format!("{:?}", Some(secret.clone())),
            "Some(Secret([redacted]))"
        );
        assert_eq!(secret.expose(), b"hunter2");
        assert_eq!(secret.expose_text().unwrap(), "hunter2");
    }

    #[test]
    fn non_utf8_is_a_validation_error_without_the_bytes() {
        let error = Secret::new(vec![0xff, 0x41]).expose_text().unwrap_err();
        assert!(matches!(error, CoreError::Validation(_)));
        assert!(!error.to_string().contains('A'));
    }
}
