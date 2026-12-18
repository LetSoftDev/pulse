//! Why Pulse could not start.

use pulse_core::CoreError;
use pulse_storage::StorageError;

/// Why Pulse could not start. Each variant is a screen in the UI (M3).
///
/// No variant holds key bytes: `MasterKey` and `Secret` never print them.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// Another Pulse uses this data directory.
    #[error("Pulse is already running")]
    AlreadyRunning,
    /// The keychain refused access or failed. Nothing was created but the
    /// data directory and its lock file.
    #[error("the keychain is not available: {0}")]
    KeychainUnavailable(CoreError),
    /// The data exists but its key is gone from the keychain. Pulse will
    /// not make a new key over it: the data would become unreadable.
    #[error("the encryption key of the existing data is missing from the keychain")]
    MasterKeyMissing,
    /// The keychain holds something that is not a master key.
    #[error("the stored encryption key is damaged")]
    MasterKeyDamaged,
    /// The key does not open the database.
    #[error("the encryption key does not open the data")]
    WrongKey,
    /// Generating a key failed (the OS random generator).
    #[error("encryption failed: {0}")]
    Crypto(#[from] pulse_storage::CryptoError),
    /// The data directory or database could not be opened.
    #[error("storage error: {0}")]
    Storage(StorageError),
    /// Another part of Pulse failed while starting (the OAuth client's
    /// TLS setup, reading the accounts to start).
    #[error("Pulse could not start: {0}")]
    Core(CoreError),
    /// The log file could not be set up.
    #[error("logging could not start: {0}")]
    Logging(String),
    /// The tokio runtime could not be built.
    #[error("the runtime could not start: {0}")]
    Runtime(#[from] std::io::Error),
}

impl From<StorageError> for StartError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Locked => Self::AlreadyRunning,
            StorageError::WrongKey => Self::WrongKey,
            other => Self::Storage(other),
        }
    }
}
