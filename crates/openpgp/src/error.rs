//! Errors of the OpenPGP crate.

/// What went wrong. Never contains key material, text or addresses: the
/// errors of `pgp` may, so they are never passed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenPgpError {
    /// The bytes are not an OpenPGP key of the kind asked for.
    #[error("not an OpenPGP key")]
    NotAKey,
    /// More than one key, or a text with more than one block: which one is
    /// meant is a guess.
    #[error("more than one OpenPGP key")]
    SeveralKeys,
    /// The key must not be used.
    #[error("the key cannot be used: {0}")]
    Key(#[from] KeyProblem),
    /// The message is encrypted, but for none of the keys given.
    #[error("encrypted for another key")]
    NoMatchingKey,
    /// Not an encrypted message, or one that was changed on its way.
    #[error("the encrypted message is damaged")]
    Damaged,
    /// The key or the message is over a limit: of its size, or of the number
    /// of its parts.
    #[error("over the size limit")]
    TooLarge,
    /// Creating a key or a message failed (should not happen with keys
    /// this crate accepted).
    #[error("the OpenPGP operation failed")]
    Failed,
}

/// Why nothing may be encrypted to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyProblem {
    /// An algorithm or format outside the list Pulse accepts, or no valid
    /// signature of the key over itself.
    #[error("not a kind of key Pulse accepts")]
    Unsupported,
    /// Its owner withdrew it.
    #[error("revoked")]
    Revoked,
    /// Its time is over.
    #[error("expired")]
    Expired,
    /// It can only sign.
    #[error("not made for encryption")]
    CannotEncrypt,
}
