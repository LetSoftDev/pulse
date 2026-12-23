//! The data directory: one entry point that lays it out and opens everything
//! in it from the master key (spec §6, ADR 0002).
//!
//! ```text
//! <dir>/            0700
//!   pulse.lock      0600, the single-instance lock (`lock_data_dir`)
//!   pulse.db        0600, SQLCipher (plus pulse.db-wal and pulse.db-shm)
//!   blobs/          0700, one encrypted <uuid>.blob file per blob
//! ```
//!
//! [`delete_data_dir`] removes exactly these files again (the wipe, U34).

use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use pulse_crypto::{KeyPurpose, MasterKey};

use crate::blobs::{EXTENSION as BLOB_EXTENSION, TEMP_EXTENSION as BLOB_TEMP_EXTENSION};
use crate::lock::{BLOB_DIR, DATABASE_FILE, LOCK_FILE, has_database};
use crate::private_dir::make_file_private;
use crate::{DataDirLock, FileBlobStore, SqliteStore, StorageError};

/// Files SQLite keeps next to the database in WAL mode.
const DATABASE_SIDE_FILES: [&str; 2] = ["pulse.db-wal", "pulse.db-shm"];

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
/// [`StorageError::WrongKey`]; an emptied or missing one whose files are
/// still there with [`StorageError::DatabaseLost`].
///
/// This blocks (file I/O, key setup and migrations), so async callers such
/// as the runtime must call it through `spawn_blocking`.
pub fn open_data_dir(lock: DataDirLock, master: &MasterKey) -> Result<DataDir, StorageError> {
    let lock = Arc::new(lock);
    let dir = lock.dir();
    has_database(dir)?;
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

/// Deletes Pulse's own files in `dir` (`pulse.db`, its WAL and SHM files,
/// `pulse.lock`, `blobs/*.blob` and `blobs/*.tmp`, then `blobs/`), then
/// `dir` if it is empty. Anything else is left, and so is a directory
/// that still holds it: the user may have pointed Pulse at a directory
/// with their own files in it, so nothing is deleted recursively.
///
/// A symlink is never followed: `dir` itself being one is
/// [`StorageError::UnsafeDirectory`]; one inside it (even under one of
/// Pulse's names) is not Pulse's and is left. A missing `dir` is fine.
///
/// Open handles do not stop it: on unix an open file is unlinked and
/// lives on until closed (the wipe runs while the UI still holds the
/// facade, and the process quits right after).
///
/// This blocks (file I/O).
pub fn delete_data_dir(dir: &Path) -> Result<(), StorageError> {
    match std::fs::symlink_metadata(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(StorageError::UnsafeDirectory("path is a symlink"));
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(StorageError::UnsafeDirectory("path is not a directory"));
        }
        Ok(_) => {}
    }
    delete_blob_dir(&dir.join(BLOB_DIR))?;
    for name in DATABASE_SIDE_FILES
        .into_iter()
        .chain([DATABASE_FILE, LOCK_FILE])
    {
        delete_own_file(&dir.join(name))?;
    }
    remove_dir_if_empty(dir)
}

/// Deletes the blob and temporary files in `blobs`, then `blobs` if it is
/// empty. A `blobs` that is not a real directory is not Pulse's.
fn delete_blob_dir(blobs: &Path) -> Result<(), StorageError> {
    match std::fs::symlink_metadata(blobs) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => return Ok(()),
        Ok(_) => {}
    }
    for entry in std::fs::read_dir(blobs)? {
        let path = entry?.path();
        let ours = path.extension().is_some_and(|extension| {
            extension == BLOB_EXTENSION || extension == BLOB_TEMP_EXTENSION
        });
        if ours {
            delete_own_file(&path)?;
        }
    }
    remove_dir_if_empty(blobs)
}

/// Deletes `path` if it is a regular file (not a symlink); a missing one
/// is fine.
fn delete_own_file(path: &Path) -> Result<(), StorageError> {
    let is_file = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata.is_file(),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !is_file {
        return Ok(());
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Removes the real directory `dir` unless something is left in it.
fn remove_dir_if_empty(dir: &Path) -> Result<(), StorageError> {
    match std::fs::remove_dir(dir) {
        Err(error)
            if !matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Err(error.into())
        }
        _ => Ok(()),
    }
}
