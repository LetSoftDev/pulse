//! Errors of the crypto crate.

/// What went wrong. Never contains key material or plaintext.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CryptoError {
    /// The operating system random generator failed.
    #[error("the system random generator failed")]
    Random,
    /// Encryption failed (should not happen with valid keys).
    #[error("encryption failed")]
    Encrypt,
    /// Wrong key, wrong passphrase, or the data was modified.
    #[error("decryption failed: wrong key or corrupted data")]
    Decrypt,
    /// The data is not in a format this version understands.
    #[error("unrecognized encrypted data format")]
    Format,
    /// A key had the wrong length.
    #[error("a key must be {expected} bytes, got {actual}")]
    KeyLength {
        /// Required length.
        expected: usize,
        /// Length given.
        actual: usize,
    },
    /// Key-derivation parameters are out of the accepted range, or the memory
    /// they need could not be allocated.
    #[error("key derivation parameters are out of range")]
    KdfParams,
    /// A key derived for another purpose was used (for example the database
    /// key to encrypt a blob).
    #[error("a key derived for another purpose was used")]
    KeyPurpose,
    /// An empty passphrase was given.
    #[error("the passphrase must not be empty")]
    EmptyPassphrase,
}
