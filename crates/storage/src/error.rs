//! Errors of the storage crate and their mapping to [`CoreError`].

use pulse_core::CoreError;

/// What went wrong in storage. Messages never contain mail content.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// The database key is wrong, or the start of the file is damaged:
    /// SQLCipher cannot tell the two apart.
    #[error("the database key is wrong or the file is not a database")]
    WrongKey,
    /// The database is empty or gone, but files it had written are there.
    /// Opening would make a new, empty one, and the next cleanup would
    /// delete those files.
    #[error("the database is empty or missing, but its files are still there")]
    DatabaseLost,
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
    /// A stored file (not a row) has a bad header or format.
    #[error("corrupt stored file: {0}")]
    CorruptFile(&'static str),
    /// The data directory is a symlink or not a directory at all.
    #[error("unsafe storage directory: {0}")]
    UnsafeDirectory(&'static str),
    /// A number does not fit the storage type.
    #[error("value out of range: {0}")]
    OutOfRange(&'static str),
    /// A value from the caller breaks a domain invariant (the core should
    /// have normalized it), so it cannot be stored.
    #[error("invalid value: {0}")]
    InvalidValue(&'static str),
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
    /// Another holder has the data directory's lock (`lock_data_dir`).
    #[error("the data directory is in use by another Pulse")]
    Locked,
    /// A blocking task was cancelled or panicked.
    #[error("a storage task failed")]
    TaskFailed,
}

impl StorageError {
    /// Maps a UNIQUE or PRIMARY KEY violation (and only those) to [`StorageError::Conflict`].
    pub(crate) fn conflict_or(error: rusqlite::Error, what: &'static str) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(failure, _)
                if matches!(
                    failure.extended_code.get(),
                    rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                        | rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY
                ) =>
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
            StorageError::Conflict(_) | StorageError::InvalidValue(_) => {
                Self::Validation(error.to_string())
            }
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

    /// The core normalizes values before they reach storage, so an invalid
    /// one is a caller bug: the UI reports it as a validation error, not as a
    /// broken database.
    #[test]
    fn invalid_value_is_a_validation_error() {
        assert!(matches!(
            CoreError::from(StorageError::InvalidValue("reference")),
            CoreError::Validation(_)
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

    #[test]
    fn primary_key_violation_becomes_conflict() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE t (a TEXT PRIMARY KEY); INSERT INTO t VALUES ('x');")
            .unwrap();
        let error = connection
            .execute("INSERT INTO t VALUES ('x')", [])
            .unwrap_err();
        assert!(matches!(
            StorageError::conflict_or(error, "t"),
            StorageError::Conflict("t")
        ));
    }

    #[test]
    fn other_constraint_violations_are_not_conflicts() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE parent (id TEXT PRIMARY KEY);
                 CREATE TABLE child (p TEXT REFERENCES parent(id), n INTEGER CHECK (n > 0));",
            )
            .unwrap();
        let foreign_key = connection
            .execute("INSERT INTO child VALUES ('missing', 1)", [])
            .unwrap_err();
        assert!(matches!(
            StorageError::conflict_or(foreign_key, "child"),
            StorageError::Sqlite(_)
        ));
        let check = connection
            .execute("INSERT INTO child VALUES (NULL, 0)", [])
            .unwrap_err();
        assert!(matches!(
            StorageError::conflict_or(check, "child"),
            StorageError::Sqlite(_)
        ));
    }
}
