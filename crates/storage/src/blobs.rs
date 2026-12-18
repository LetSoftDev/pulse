//! [`BlobStore`] as encrypted files, one per blob (spec §6).
//!
//! File format: `"PLSB" ‖ version u8 ‖ nonce ‖ ciphertext`, sealed with the
//! blob key and the associated data `"PLSB" ‖ version ‖ blob id`, so a file
//! cannot be swapped for another blob's file unnoticed.
//!
//! Whole blobs are held in memory while sealing and opening. Streaming large
//! attachments would need a chunked AEAD (STREAM construction) as format
//! version 2 plus a streaming blob port.
//!
//! One data directory has exactly one store instance: `open` deletes stale
//! temporary files, which would race with a second instance's writes.
//!
//! File names are built from the [`BlobId`] (a UUID we generate) only, never
//! from attachment names or other untrusted input.

use std::fmt;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use pulse_core::ports::BlobStore;
use pulse_core::{BlobId, CoreResult};
use pulse_crypto::{KeyPurpose, PurposeKey, open, seal};

use crate::StorageError;
use crate::lock::DataDirLock;
use crate::private_dir::{prepare_private_dir, sync_dir};

const MAGIC: &[u8; 4] = b"PLSB";
const VERSION: u8 = 1;
pub(crate) const EXTENSION: &str = "blob";
pub(crate) const TEMP_EXTENSION: &str = "tmp";

/// Encrypted blob files in one private directory.
///
/// `Debug` prints the type name only, like `Database`: the directory path
/// usually contains the OS user name.
pub struct FileBlobStore {
    dir: PathBuf,
    key: Arc<PurposeKey>,
    /// The data directory's lock, when opened through `open_data_dir`
    /// (see `Database`).
    lock: Option<Arc<DataDirLock>>,
}

impl fmt::Debug for FileBlobStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileBlobStore").finish_non_exhaustive()
    }
}

impl FileBlobStore {
    /// Uses (and creates, readable only by the user) `dir`. `key` must be the
    /// [`KeyPurpose::Blob`] key. Refuses a symlink or non-directory, tightens
    /// loose permissions and removes temporary files left by a crash.
    ///
    /// Applications open the whole data directory with
    /// [`open_data_dir`](crate::open_data_dir) instead. This blocks (file
    /// I/O), so async callers must call it through `spawn_blocking`.
    pub fn open(dir: impl Into<PathBuf>, key: PurposeKey) -> Result<Self, StorageError> {
        if key.purpose() != KeyPurpose::Blob {
            return Err(StorageError::WrongKeyPurpose);
        }
        let dir = dir.into();
        prepare_private_dir(&dir)?;
        remove_stale_temporary_files(&dir)?;
        Ok(Self {
            dir,
            key: Arc::new(key),
            lock: None,
        })
    }

    /// The same store, holding the data directory's lock.
    pub(crate) fn holding(mut self, lock: Arc<DataDirLock>) -> Self {
        self.lock = Some(lock);
        self
    }

    fn path(&self, id: BlobId) -> PathBuf {
        self.dir.join(format!("{id}.{EXTENSION}"))
    }

    fn temporary_path(&self, id: BlobId) -> PathBuf {
        self.dir.join(format!("{id}.{TEMP_EXTENSION}"))
    }
}

#[async_trait]
impl BlobStore for FileBlobStore {
    async fn put(&self, bytes: &[u8]) -> CoreResult<BlobId> {
        let id = BlobId::new();
        let plaintext = bytes.to_vec();
        let key = Arc::clone(&self.key);
        let temporary = self.temporary_path(id);
        let target = self.path(id);
        let lock = self.lock.clone();
        // Sealing and writing share one blocking task: CPU-heavy work stays
        // off the async threads; the plaintext copy is freed (not wiped)
        // when the closure ends.
        // A cancelled `put` can leave a blob nothing refers to; the orphan
        // collection at start deletes it.
        tokio::task::spawn_blocking(move || {
            // A cancelled `put` keeps writing: it keeps the directory too.
            let _lock = lock;
            let sealed = seal(&key, &plaintext, &associated_data(id))?;
            let result = write_atomically(&temporary, &target, &sealed);
            if result.is_err() {
                // Best effort: the original error is the one worth reporting.
                let _ = std::fs::remove_file(&temporary);
            }
            result
        })
        .await
        .map_err(|_| StorageError::TaskFailed)??;
        Ok(id)
    }

    async fn get(&self, id: BlobId) -> CoreResult<Vec<u8>> {
        let encoded = match tokio::fs::read(self.path(id)).await {
            Ok(encoded) => encoded,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(StorageError::NotFound("blob").into());
            }
            Err(error) => return Err(StorageError::from(error).into()),
        };
        let key = Arc::clone(&self.key);
        let decoded = tokio::task::spawn_blocking(move || decode(&key, id, &encoded))
            .await
            .map_err(|_| StorageError::TaskFailed)??;
        Ok(decoded)
    }

    async fn delete(&self, id: BlobId) -> CoreResult<()> {
        match tokio::fs::remove_file(self.path(id)).await {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(StorageError::from(error).into())
            }
            _ => Ok(()),
        }
    }

    async fn ids(&self) -> CoreResult<Vec<BlobId>> {
        let dir = self.dir.clone();
        let ids = tokio::task::spawn_blocking(move || scan_ids(&dir))
            .await
            .map_err(|_| StorageError::TaskFailed)??;
        Ok(ids)
    }

    async fn usage_bytes(&self) -> CoreResult<u64> {
        let dir = self.dir.clone();
        let total = tokio::task::spawn_blocking(move || scan_usage(&dir))
            .await
            .map_err(|_| StorageError::TaskFailed)??;
        Ok(total)
    }
}

/// The ids of the `<uuid>.blob` files; other names are not ours.
fn scan_ids(dir: &Path) -> Result<Vec<BlobId>, StorageError> {
    let mut ids = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .is_none_or(|extension| extension != EXTENSION)
        {
            continue;
        }
        if let Some(id) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse().ok())
        {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Sums the sizes of `.blob` files. Runs in one blocking task; a blob deleted
/// between listing and `metadata` simply no longer counts.
fn scan_usage(dir: &Path) -> Result<u64, StorageError> {
    let mut total = 0_u64;
    for entry in std::fs::read_dir(dir)? {
        total += entry_size(entry)?;
    }
    Ok(total)
}

fn entry_size(entry: std::io::Result<std::fs::DirEntry>) -> Result<u64, StorageError> {
    let entry = match entry {
        Ok(entry) => entry,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    if entry
        .path()
        .extension()
        .is_none_or(|extension| extension != EXTENSION)
    {
        return Ok(0);
    }
    match entry.metadata() {
        Ok(metadata) if metadata.is_file() => Ok(metadata.len()),
        Ok(_) => Ok(0),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error.into()),
    }
}

fn associated_data(id: BlobId) -> Vec<u8> {
    let mut aad = Vec::with_capacity(MAGIC.len() + 1 + 36);
    aad.extend_from_slice(MAGIC);
    aad.push(VERSION);
    aad.extend_from_slice(id.to_string().as_bytes());
    aad
}

fn decode(key: &PurposeKey, id: BlobId, encoded: &[u8]) -> Result<Vec<u8>, StorageError> {
    let sealed = encoded
        .strip_prefix(MAGIC.as_slice())
        .and_then(|rest| rest.strip_prefix(&[VERSION]))
        .ok_or(StorageError::CorruptFile("blob header"))?;
    Ok(open(key, sealed, &associated_data(id))?)
}

/// Writes header and sealed bytes to `temporary`, fsyncs, renames to
/// `target` and fsyncs the directory so the rename survives a power cut.
/// Durability cannot be tested without crash injection.
fn write_atomically(temporary: &Path, target: &Path, sealed: &[u8]) -> Result<(), StorageError> {
    let mut file = create_private_file(temporary)?;
    file.write_all(MAGIC)?;
    file.write_all(&[VERSION])?;
    file.write_all(sealed)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(temporary, target)?;
    if let Some(parent) = target.parent() {
        sync_dir(parent)?;
    }
    Ok(())
}

/// `create_new` refuses to follow a planted symlink or reuse a file.
fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn remove_stale_temporary_files(dir: &Path) -> Result<(), StorageError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        // Only files we could have written; anything else is not ours.
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension == TEMP_EXTENSION)
        {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}
