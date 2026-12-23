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
    /// The key does not open the database, or the file is damaged.
    #[error("the encryption key does not open the data")]
    WrongKey,
    /// The database is empty or gone, its files are still there.
    #[error("the database is empty or missing")]
    DatabaseLost,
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
            StorageError::DatabaseLost => Self::DatabaseLost,
            other => Self::Storage(other),
        }
    }
}

/// The group a [`StartError`] belongs to: one screen each in the UI,
/// which needs no storage or crypto types to tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartErrorKind {
    /// Another Pulse uses this data directory.
    AlreadyRunning,
    /// The keychain refused access or failed.
    KeychainUnavailable,
    /// The data's key is gone from the keychain.
    MasterKeyMissing,
    /// The keychain holds something that is not a master key.
    MasterKeyDamaged,
    /// The key does not open the data, or the data is damaged.
    WrongKey,
    /// The database is empty or gone.
    DatabaseLost,
    /// Anything else (storage, crypto, logging, the runtime).
    Other,
}

impl StartError {
    /// Which screen explains this error.
    #[must_use]
    pub fn kind(&self) -> StartErrorKind {
        match self {
            Self::AlreadyRunning => StartErrorKind::AlreadyRunning,
            Self::KeychainUnavailable(_) => StartErrorKind::KeychainUnavailable,
            Self::MasterKeyMissing => StartErrorKind::MasterKeyMissing,
            Self::MasterKeyDamaged => StartErrorKind::MasterKeyDamaged,
            Self::WrongKey => StartErrorKind::WrongKey,
            Self::DatabaseLost => StartErrorKind::DatabaseLost,
            Self::Crypto(_)
            | Self::Storage(_)
            | Self::Core(_)
            | Self::Logging(_)
            | Self::Runtime(_) => StartErrorKind::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_start_error_has_a_kind() {
        let cases = [
            (StartError::AlreadyRunning, StartErrorKind::AlreadyRunning),
            (
                StartError::KeychainUnavailable(CoreError::Auth("locked".into())),
                StartErrorKind::KeychainUnavailable,
            ),
            (
                StartError::MasterKeyMissing,
                StartErrorKind::MasterKeyMissing,
            ),
            (
                StartError::MasterKeyDamaged,
                StartErrorKind::MasterKeyDamaged,
            ),
            (StartError::WrongKey, StartErrorKind::WrongKey),
            (StartError::DatabaseLost, StartErrorKind::DatabaseLost),
            (
                StartError::Crypto(pulse_storage::CryptoError::Random),
                StartErrorKind::Other,
            ),
            (
                StartError::Storage(StorageError::CorruptFile("db")),
                StartErrorKind::Other,
            ),
            (
                StartError::Core(CoreError::Network("down".into())),
                StartErrorKind::Other,
            ),
            (StartError::Logging("full".into()), StartErrorKind::Other),
            (
                StartError::Runtime(std::io::Error::other("no threads")),
                StartErrorKind::Other,
            ),
        ];
        for (error, kind) in cases {
            assert_eq!(error.kind(), kind, "{error}");
        }
    }

    #[test]
    fn storage_errors_that_have_a_screen_keep_it() {
        assert_eq!(
            StartError::from(StorageError::Locked).kind(),
            StartErrorKind::AlreadyRunning
        );
        assert_eq!(
            StartError::from(StorageError::WrongKey).kind(),
            StartErrorKind::WrongKey
        );
        assert_eq!(
            StartError::from(StorageError::DatabaseLost).kind(),
            StartErrorKind::DatabaseLost
        );
    }
}
