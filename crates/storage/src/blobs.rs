//! [`BlobStore`] as encrypted files, one per blob (spec §6).
//!
//! File format: `"PLSB" ‖ version u8 ‖ nonce ‖ ciphertext`, sealed with the
//! blob key and the associated data `"PLSB" ‖ version ‖ blob id`, so a file
//! cannot be swapped for another blob's file unnoticed.
//!
//! File names are built from the [`BlobId`] (a UUID we generate) only, never
//! from attachment names or other untrusted input.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use pulse_core::ports::BlobStore;
use pulse_core::{BlobId, CoreResult};
use pulse_crypto::{KeyPurpose, PurposeKey, open, seal};

use crate::StorageError;

const MAGIC: &[u8; 4] = b"PLSB";
const VERSION: u8 = 1;
const EXTENSION: &str = "blob";
const TEMP_EXTENSION: &str = "tmp";

/// Encrypted blob files in one private directory.
#[derive(Debug)]
pub struct FileBlobStore {
    dir: PathBuf,
    key: Arc<PurposeKey>,
}

impl FileBlobStore {
    /// Uses (and creates, readable only by the user) `dir`. `key` must be the
    /// [`KeyPurpose::Blob`] key.
    pub fn open(dir: impl Into<PathBuf>, key: PurposeKey) -> Result<Self, StorageError> {
        if key.purpose() != KeyPurpose::Blob {
            return Err(StorageError::WrongKeyPurpose);
        }
        let dir = dir.into();
        create_private_dir(&dir)?;
        Ok(Self {
            dir,
            key: Arc::new(key),
        })
    }

    fn path(&self, id: BlobId) -> PathBuf {
        self.dir.join(format!("{id}.{EXTENSION}"))
    }

    fn temporary_path(&self, id: BlobId) -> PathBuf {
        self.dir.join(format!("{id}.{TEMP_EXTENSION}"))
    }

    /// Runs CPU-heavy sealing/opening off the async threads.
    async fn with_key<T, F>(&self, work: F) -> Result<T, StorageError>
    where
        F: FnOnce(&PurposeKey) -> Result<T, StorageError> + Send + 'static,
        T: Send + 'static,
    {
        let key = Arc::clone(&self.key);
        tokio::task::spawn_blocking(move || work(&key))
            .await
            .map_err(|_| StorageError::TaskFailed)?
    }

    /// Writes to a temporary file in the same directory, flushes it to disk
    /// and renames it into place, so a crash never leaves a half-written blob.
    async fn write_atomically(&self, id: BlobId, encoded: Vec<u8>) -> Result<(), StorageError> {
        let temporary = self.temporary_path(id);
        let target = self.path(id);
        tokio::task::spawn_blocking(move || {
            let result = write_synced(&temporary, &encoded)
                .and_then(|()| std::fs::rename(&temporary, &target));
            if result.is_err() {
                // Best effort: the original error is the one worth reporting.
                let _ = std::fs::remove_file(&temporary);
            }
            result
        })
        .await
        .map_err(|_| StorageError::TaskFailed)??;
        Ok(())
    }
}

#[async_trait]
impl BlobStore for FileBlobStore {
    async fn put(&self, bytes: &[u8]) -> CoreResult<BlobId> {
        let id = BlobId::new();
        let plaintext = bytes.to_vec();
        let encoded = self
            .with_key(move |key| encode(key, id, &plaintext))
            .await?;
        self.write_atomically(id, encoded).await?;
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
        Ok(self.with_key(move |key| decode(key, id, &encoded)).await?)
    }

    async fn delete(&self, id: BlobId) -> CoreResult<()> {
        match tokio::fs::remove_file(self.path(id)).await {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(StorageError::from(error).into())
            }
            _ => Ok(()),
        }
    }

    async fn usage_bytes(&self) -> CoreResult<u64> {
        let mut total = 0_u64;
        let mut entries = tokio::fs::read_dir(&self.dir)
            .await
            .map_err(StorageError::from)?;
        while let Some(entry) = entries.next_entry().await.map_err(StorageError::from)? {
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == EXTENSION)
            {
                total += entry.metadata().await.map_err(StorageError::from)?.len();
            }
        }
        Ok(total)
    }
}

fn associated_data(id: BlobId) -> Vec<u8> {
    let mut aad = Vec::with_capacity(MAGIC.len() + 1 + 36);
    aad.extend_from_slice(MAGIC);
    aad.push(VERSION);
    aad.extend_from_slice(id.to_string().as_bytes());
    aad
}

fn encode(key: &PurposeKey, id: BlobId, plaintext: &[u8]) -> Result<Vec<u8>, StorageError> {
    let sealed = seal(key, plaintext, &associated_data(id))?;
    let mut encoded = Vec::with_capacity(MAGIC.len() + 1 + sealed.len());
    encoded.extend_from_slice(MAGIC);
    encoded.push(VERSION);
    encoded.extend_from_slice(&sealed);
    Ok(encoded)
}

fn decode(key: &PurposeKey, id: BlobId, encoded: &[u8]) -> Result<Vec<u8>, StorageError> {
    let sealed = encoded
        .strip_prefix(MAGIC.as_slice())
        .and_then(|rest| rest.strip_prefix(&[VERSION]))
        .ok_or(StorageError::CorruptRow("blob header"))?;
    Ok(open(key, sealed, &associated_data(id))?)
}

fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}
