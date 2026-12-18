//! The data directory: one entry point that lays it out and opens everything
//! in it from the master key (spec §6, ADR 0002).
//!
//! ```text
//! <dir>/            0700
//!   pulse.lock      0600, the single-instance lock (`lock_data_dir`)
//!   pulse.db        0600, SQLCipher (plus pulse.db-wal and pulse.db-shm)
//!   blobs/          0700, one encrypted <uuid>.blob file per blob
//! ```

use std::sync::Arc;

use pulse_crypto::{KeyPurpose, MasterKey};

use crate::lock::DATABASE_FILE;
use crate::private_dir::make_file_private;
use crate::{DataDirLock, FileBlobStore, SqliteStore, StorageError};

/// Files SQLite keeps next to the database in WAL mode.
const DATABASE_SIDE_FILES: [&str; 2] = ["pulse.db-wal", "pulse.db-shm"];
/// The blob directory inside the data directory.
const BLOB_DIR: &str = "blobs";

/// Everything opened from one data directory.
///
/// A struct rather than a tuple so call sites read `data.store` and
/// `data.blobs`, and a later addition does not reorder anything.
///
/// Search is built from the store and is not part of this struct, because
/// storage must not depend on `pulse-search` (only search → storage is
/// allowed, `docs/ENGINEERING.md` §1):
/// `FtsSearch::new(data.store.database().clone())`.
#[derive(Debug)]
pub struct DataDir {
    /// The encrypted database with every store port.
    pub store: SqliteStore,
    /// The encrypted blob files.
    pub blobs: FileBlobStore,
}

/// Opens (or creates) the data directory that `lock` holds, with keys
/// derived from `master`.
///
/// [`lock_data_dir`](crate::lock_data_dir) has made the directory private
/// (0700, no symlink). This opens `pulse.db` with the
/// [`KeyPurpose::Database`] key, sets it and its WAL files to 0600 (SQLite
/// creates them under the umask), and opens `blobs/` with the
/// [`KeyPurpose::Blob`] key. The store and blob handles keep the lock:
/// the directory is released when the last of them is dropped.
///
/// A key that did not create the database fails with
/// [`StorageError::WrongKey`].
///
/// This blocks (file I/O, key setup and migrations), so async callers such
/// as the runtime must call it through `spawn_blocking`.
pub fn open_data_dir(lock: DataDirLock, master: &MasterKey) -> Result<DataDir, StorageError> {
    let lock = Arc::new(lock);
    let dir = lock.dir();
    let database = dir.join(DATABASE_FILE);
    let store = SqliteStore::open(&database, &master.derive(KeyPurpose::Database))?;
    make_file_private(&database)?;
    for side_file in DATABASE_SIDE_FILES {
        make_file_private(&dir.join(side_file))?;
    }
    let blobs = FileBlobStore::open(dir.join(BLOB_DIR), master.derive(KeyPurpose::Blob))?;
    Ok(DataDir {
        store: store.holding(Arc::clone(&lock)),
        blobs: blobs.holding(lock),
    })
}
