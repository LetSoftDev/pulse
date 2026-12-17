//! Errors of the storage crate and their mapping to [`CoreError`].

use pulse_core::CoreError;

/// What went wrong in storage. Messages never contain mail content.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// The database key is wrong (or the file is not a Pulse database).
    #[error("the database key is wrong or the file is not a database")]
    WrongKey,
    /// A key derived for another purpose was passed.
    #[error("a key for another purpose was used")]
    WrongKeyPurpose,
    /// The database was written by a newer Pulse.
    #[error("database schema version {found} is newer than supported version {supported}")]
    SchemaTooNew {
        /// Version found in the file.
        found: usize,
        /// Highest version this build knows.
        supported: usize,
    },
    /// A stored value could not be read back.
    #[error("corrupt stored value: {0}")]
    CorruptRow(&'static str),
    /// A number does not fit the storage type.
    #[error("value out of range: {0}")]
    OutOfRange(&'static str),
    /// The requested item does not exist.
    #[error("{0} not found")]
    NotFound(&'static str),
    /// A unique item already exists.
    #[error("{0} already exists")]
    Conflict(&'static str),
    /// SQLite failed.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// File I/O failed.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// Encryption or decryption failed.
    #[error("encryption error: {0}")]
    Crypto(#[from] pulse_crypto::CryptoError),
    /// A previous panic left the connection lock poisoned.
    #[error("the database lock is poisoned")]
    Poisoned,
    /// A blocking task was cancelled or panicked.
    #[error("a storage task failed")]
    TaskFailed,
}

impl StorageError {
    /// Maps a unique-constraint violation to [`StorageError::Conflict`].
    // Used by the store modules added in the next tasks.
    #[allow(dead_code)]
    pub(crate) fn conflict_or(error: rusqlite::Error, what: &'static str) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(failure, _)
                if failure.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Self::Conflict(what)
            }
            other => Self::Sqlite(other),
        }
    }
}

impl From<StorageError> for CoreError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::NotFound(what) => Self::NotFound(what.to_owned()),
            StorageError::Conflict(_) => Self::Validation(error.to_string()),
            other => Self::Storage(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_to_core_error_categories() {
        assert!(matches!(
            CoreError::from(StorageError::NotFound("account")),
            CoreError::NotFound(_)
        ));
        assert!(matches!(
            CoreError::from(StorageError::Conflict("account")),
            CoreError::Validation(_)
        ));
        assert!(matches!(
            CoreError::from(StorageError::WrongKey),
            CoreError::Storage(_)
        ));
    }

    #[test]
    fn unique_violation_becomes_conflict() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE t (a TEXT UNIQUE); INSERT INTO t VALUES ('x');")
            .unwrap();
        let error = connection
            .execute("INSERT INTO t VALUES ('x')", [])
            .unwrap_err();
        assert!(matches!(
            StorageError::conflict_or(error, "t"),
            StorageError::Conflict("t")
        ));
    }
}
