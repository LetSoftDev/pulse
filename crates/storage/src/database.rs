//! The encrypted SQLite connection.

use std::fmt::{self, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use pulse_crypto::{KeyPurpose, PurposeKey};
use rusqlite::{Connection, ErrorCode};
use zeroize::Zeroizing;

use crate::StorageError;
use crate::migrations::migrate;

/// A shared SQLite connection. Cheap to clone.
///
/// One connection behind a mutex is enough for a desktop client and keeps
/// transactions simple; all work runs on tokio's blocking pool.
#[derive(Clone)]
pub struct Database {
    connection: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens (or creates) the encrypted database at `path` and migrates it.
    /// `key` must be the [`KeyPurpose::Database`] key.
    ///
    /// This blocks (file I/O, key setup and migrations), so async callers
    /// such as the runtime must call it through `spawn_blocking`.
    pub fn open(path: &Path, key: &PurposeKey) -> Result<Self, StorageError> {
        if key.purpose() != KeyPurpose::Database {
            return Err(StorageError::WrongKeyPurpose);
        }
        let connection = Connection::open(path)?;
        // Build the statement in a zeroizing buffer so our copy of the key
        // text is wiped (`pragma_update` would leave one more). SQLite still
        // keeps its own unwiped copies of the statement text; the threat
        // model accepts in-memory key copies.
        connection.execute_batch(&key_statement(key))?;
        // SQLCipher only notices a wrong key on the first read.
        match connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        }) {
            Err(rusqlite::Error::SqliteFailure(failure, _))
                if failure.code == ErrorCode::NotADatabase =>
            {
                return Err(StorageError::WrongKey);
            }
            other => {
                other?;
            }
        }
        // WAL makes commits cheaper (appends to a log) and crash-safe;
        // SQLCipher encrypts WAL pages like the main file.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        Self::prepare(connection)
    }

    /// An unencrypted in-memory database with the full schema, for tests.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StorageError> {
        // SQLite ignores the schema's foreign keys (and their cascades)
        // unless this is on for the connection.
        connection.pragma_update(None, "foreign_keys", "ON")?;
        // Keep temporary tables and sort spills in memory, never on disk
        // unencrypted (spec §6).
        connection.pragma_update(None, "temp_store", "MEMORY")?;
        // Overwrite deleted content with zeros instead of leaving it in free
        // pages (FTS5 needs its own option, set in the migration).
        connection.pragma_update(None, "secure_delete", "ON")?;
        // `INSERT OR REPLACE` deletes rows without firing DELETE triggers
        // otherwise, corrupting the FTS index.
        connection.pragma_update(None, "recursive_triggers", "ON")?;
        // The store reuses ~30 statements; ingest runs them thousands of
        // times per batch, so keep them all prepared (default is 16).
        connection.set_prepared_statement_cache_capacity(64);
        migrate(&mut connection)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    /// Runs `work` with exclusive access to the connection on the blocking
    /// pool. Use `connection.transaction()` inside for atomic changes.
    pub async fn call<T, F>(&self, work: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> Result<T, StorageError> + Send + 'static,
        T: Send + 'static,
    {
        let connection = Arc::clone(&self.connection);
        tokio::task::spawn_blocking(move || {
            // A panic in earlier work leaves the lock poisoned, but never a
            // half-applied change: rusqlite transactions roll back on drop.
            // So the connection is safe to keep using.
            let mut guard = connection.lock().unwrap_or_else(PoisonError::into_inner);
            work(&mut guard)
        })
        .await
        .map_err(|_| StorageError::TaskFailed)?
    }
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Database")
    }
}

/// `PRAGMA key = "x'<hex>'";`: SQLCipher's syntax for a raw 256-bit key
/// (no extra KDF), in a buffer that is wiped on drop.
fn key_statement(key: &PurposeKey) -> Zeroizing<String> {
    let mut statement = Zeroizing::new(String::with_capacity(80));
    statement.push_str("PRAGMA key = \"x'");
    for byte in key.expose_bytes() {
        // Writing to a String cannot fail.
        let _ = write!(statement, "{byte:02x}");
    }
    statement.push_str("'\";");
    statement
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_crypto::MasterKey;

    fn key(seed: u8, purpose: KeyPurpose) -> PurposeKey {
        MasterKey::from_bytes(&[seed; 32]).unwrap().derive(purpose)
    }

    /// Lowercase hex of the key, built only for tests; never print it.
    fn hex(key: &PurposeKey) -> String {
        key.expose_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[tokio::test]
    async fn reopening_with_the_same_key_sees_the_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pulse.db");
        let db = Database::open(&path, &key(1, KeyPurpose::Database)).unwrap();
        db.call(|conn| {
            Ok(conn.execute(
                "INSERT INTO contacts (id, address) VALUES ('k', 'a@pulse.example')",
                [],
            )?)
        })
        .await
        .unwrap();
        drop(db);

        let db = Database::open(&path, &key(1, KeyPurpose::Database)).unwrap();
        let count: i64 = db
            .call(|conn| Ok(conn.query_row("SELECT count(*) FROM contacts", [], |row| row.get(0))?))
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn wrong_key_and_wrong_purpose_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pulse.db");
        drop(Database::open(&path, &key(1, KeyPurpose::Database)).unwrap());
        assert!(matches!(
            Database::open(&path, &key(2, KeyPurpose::Database)),
            Err(StorageError::WrongKey)
        ));
        assert!(matches!(
            Database::open(&path, &key(1, KeyPurpose::Blob)),
            Err(StorageError::WrongKeyPurpose)
        ));
    }

    #[test]
    fn debug_hides_everything() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(format!("{db:?}"), "Database");
    }

    #[test]
    fn the_key_is_a_raw_key_not_a_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pulse.db");
        let database_key = key(3, KeyPurpose::Database);
        drop(Database::open(&path, &database_key).unwrap());
        let hex = hex(&database_key);

        // The documented SQLCipher raw-key form opens the file.
        let raw = Connection::open(&path).unwrap();
        raw.execute_batch(&format!("PRAGMA key = \"x'{hex}'\";"))
            .unwrap();
        let tables: i64 = raw
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .unwrap();
        assert!(tables > 0);
        drop(raw);

        // The same hex as a passphrase (no x'..' wrapper) must not.
        let passphrase = Connection::open(&path).unwrap();
        passphrase
            .execute_batch(&format!("PRAGMA key = '{hex}';"))
            .unwrap();
        assert!(
            passphrase
                .query_row("SELECT count(*) FROM sqlite_master", [], |row| row
                    .get::<_, i64>(0))
                .is_err()
        );
    }

    #[test]
    fn a_plaintext_sqlite_file_is_reported_as_wrong_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plain.db");
        let plain = Connection::open(&path).unwrap();
        plain
            .execute_batch("CREATE TABLE t (x TEXT); INSERT INTO t VALUES ('hello');")
            .unwrap();
        drop(plain);
        assert!(matches!(
            Database::open(&path, &key(5, KeyPurpose::Database)),
            Err(StorageError::WrongKey)
        ));
    }

    #[test]
    fn hardening_pragmas_are_applied() {
        let dir = tempfile::tempdir().unwrap();
        let db =
            Database::open(&dir.path().join("pulse.db"), &key(4, KeyPurpose::Database)).unwrap();
        let guard = db.connection.lock().unwrap();
        let pragma = |name: &str| -> i64 {
            guard
                .pragma_query_value(None, name, |row| row.get(0))
                .unwrap()
        };
        assert_eq!(pragma("foreign_keys"), 1);
        assert_eq!(pragma("secure_delete"), 1);
        assert_eq!(pragma("recursive_triggers"), 1);
        assert_eq!(pragma("temp_store"), 2); // MEMORY
        let mode: String = guard
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }
}
