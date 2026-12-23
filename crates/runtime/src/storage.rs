//! Opening the encrypted data with the keychain's master key (spec §6).

use std::path::Path;

use pulse_core::Secret;
use pulse_core::model::SecretRef;
use pulse_core::ports::SecretStore;
use pulse_storage::{DataDir, DataDirLock, MasterKey, StorageError};

use crate::StartError;

/// Opens the data in `dir` with the master key from `secrets`, in the
/// order that never loses data (M2.4 plan, decision 9):
///
/// 1. Lock the directory: another Pulse on it is `AlreadyRunning`.
/// 2. Read the master key. A refused keychain is `KeychainUnavailable`;
///    by then only the directory and its lock file exist.
/// 3. No key: if a database exists, `MasterKeyMissing` (a new key would
///    make the data unreadable); otherwise make a key and store it
///    **before** the database is created with it.
///    A database that is empty or gone while its files are still there is
///    `DatabaseLost`, before any key is made.
/// 4. Open the database and blobs; a key that does not open them is
///    `WrongKey`.
///
/// The returned [`DataDir`] holds the lock until its last handle is
/// dropped.
pub(crate) async fn open_storage(
    dir: &Path,
    secrets: &dyn SecretStore,
) -> Result<DataDir, StartError> {
    let owned = dir.to_owned();
    let (lock, existing) = blocking(move || lock_and_look(&owned)).await??;
    let key = master_key(secrets, existing).await?;
    blocking(move || pulse_storage::open_data_dir(lock, &key))
        .await?
        .map_err(StartError::from)
}

/// The lock, and whether the directory already holds a database.
fn lock_and_look(dir: &Path) -> Result<(DataDirLock, bool), StorageError> {
    let lock = pulse_storage::lock_data_dir(dir)?;
    let existing = pulse_storage::has_database(dir)?;
    Ok((lock, existing))
}

/// The stored master key, or a new one stored first if there is no data
/// it could have encrypted.
async fn master_key(secrets: &dyn SecretStore, existing: bool) -> Result<MasterKey, StartError> {
    let name = SecretRef::master_key();
    let stored = secrets
        .get(&name)
        .await
        .map_err(StartError::KeychainUnavailable)?;
    match stored {
        Some(secret) => {
            MasterKey::from_bytes(secret.expose()).map_err(|_| StartError::MasterKeyDamaged)
        }
        None if existing => Err(StartError::MasterKeyMissing),
        None => {
            let key = MasterKey::generate()?;
            let secret = Secret::new(key.expose_bytes().to_vec());
            secrets
                .put(&name, &secret)
                .await
                .map_err(StartError::KeychainUnavailable)?;
            Ok(key)
        }
    }
}

/// Runs file work off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, StartError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| StartError::Storage(StorageError::TaskFailed))
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
