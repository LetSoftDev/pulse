//! The single-instance lock of the data directory (spec §6): one Pulse,
//! and one runtime within it, owns the database and the blob files.

use std::fmt;
use std::fs::{File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::StorageError;
use crate::blobs::EXTENSION as BLOB_EXTENSION;
use crate::private_dir::{make_file_private, prepare_private_dir};

/// The lock file inside the data directory.
pub(crate) const LOCK_FILE: &str = "pulse.lock";
/// The database file inside the data directory.
pub(crate) const DATABASE_FILE: &str = "pulse.db";
/// The blob directory inside the data directory.
pub(crate) const BLOB_DIR: &str = "blobs";

/// Holds the data directory for this process: another Pulse (or a second
/// runtime in this one) opening it would race on the database and the
/// blob directory. Released when dropped; the OS releases it if the
/// process dies.
///
/// [`open_data_dir`](crate::open_data_dir) takes it, and the store and
/// blob handles keep it, so it is released only when the last of them is
/// dropped.
///
/// `Debug` hides the path, which usually contains the OS user name.
pub struct DataDirLock {
    _file: File,
    dir: PathBuf,
}

impl DataDirLock {
    /// The locked directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl fmt::Debug for DataDirLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DataDirLock")
    }
}

/// Creates `dir` privately (0700, as [`open_data_dir`](crate::open_data_dir)
/// does) and takes the lock file `pulse.lock` in it.
/// [`StorageError::Locked`] if another holder has it.
///
/// This blocks (file I/O), but only briefly: it never waits for the lock.
pub fn lock_data_dir(dir: &Path) -> Result<DataDirLock, StorageError> {
    prepare_private_dir(dir)?;
    let path = dir.join(LOCK_FILE);
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    make_file_private(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(DataDirLock {
            _file: file,
            dir: dir.to_owned(),
        }),
        Err(TryLockError::WouldBlock) => Err(StorageError::Locked),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Whether `dir` holds a database. Then a missing master key is an error,
/// never a reason to make a new key (the data would become unreadable).
///
/// Only "not found" means no database. Any other error (no permission,
/// an I/O error) is returned: not knowing must never lead to a new key.
///
/// [`StorageError::DatabaseLost`] if there was one: the blob directory is
/// made after the first database, so next to it an empty file is no fresh
/// start (a crash or a full disk emptied it), and blob files without a
/// database belong to one that was deleted.
pub fn has_database(dir: &Path) -> Result<bool, StorageError> {
    let blobs = dir.join(BLOB_DIR);
    match std::fs::symlink_metadata(dir.join(DATABASE_FILE)) {
        Ok(file) if file.len() == 0 && blobs.try_exists()? => Err(StorageError::DatabaseLost),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if holds_blob_files(&blobs)? {
                Err(StorageError::DatabaseLost)
            } else {
                Ok(false)
            }
        }
        Err(error) => Err(error.into()),
    }
}

/// Whether `blobs` holds a blob file; a missing directory holds none.
fn holds_blob_files(blobs: &Path) -> Result<bool, StorageError> {
    let entries = match std::fs::read_dir(blobs) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        if Path::new(&entry?.file_name()).extension() == Some(BLOB_EXTENSION.as_ref()) {
            return Ok(true);
        }
    }
    Ok(false)
}
