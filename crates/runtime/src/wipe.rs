//! Deleting all of Pulse's local data (spec §6, U34): what to delete and
//! how failures are reported. [`PulseRuntime::wipe`](crate::PulseRuntime::wipe)
//! runs the steps in order.

use pulse_core::AccountId;
use pulse_core::model::SecretRef;
use pulse_core::ports::{SecretStore, Store};
use pulse_storage::StorageError;

/// Whether a wipe also deletes the master key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WipeScope {
    /// Also the master key: the default data directory, the only one that
    /// uses it.
    WithMasterKey,
    /// Keep the master key: `PULSE_DATA_DIR` is set, and another data
    /// directory of this OS user may be encrypted with the same key.
    KeepMasterKey,
}

/// Why a wipe did not delete everything.
#[derive(Debug, thiserror::Error)]
pub enum WipeError {
    /// This many keychain entries (sign-ins, encryption keys, or the master
    /// key) could not be deleted; the data files were deleted anyway. The user can remove
    /// the "Pulse" entries in Keychain Access.
    #[error("{0} keychain entries could not be deleted")]
    Secrets(u32),
    /// Pulse's files in the data directory could not all be deleted;
    /// `keychain_left` keychain entries were not deleted either (0 if
    /// they all were).
    #[error("the data files could not be deleted ({keychain_left} keychain entries left): {error}")]
    Files {
        /// Why the files could not be deleted.
        error: StorageError,
        /// Keychain entries left behind, as in [`WipeError::Secrets`].
        keychain_left: u32,
    },
    /// `wipe` was called on a thread inside a tokio runtime, where it
    /// cannot wait for the workers. Nothing was deleted; Pulse was stopped
    /// as a dropped runtime is (without the workers' grace period).
    #[error("wipe must run on a plain thread, not inside an async runtime")]
    InsideAsyncRuntime,
}

/// Deletes every account's keychain entry (accounts being removed too)
/// and, with [`WipeScope::WithMasterKey`], the master key. A failure does
/// not stop the others; returns how many failed. Accounts that cannot be
/// listed count as one failure: their entries stay.
pub(crate) async fn delete_secrets(
    store: &dyn Store,
    secrets: &dyn SecretStore,
    scope: WipeScope,
) -> u32 {
    let mut failures = 0;
    let mut names = match account_secrets(store).await {
        Ok(names) => names,
        Err(error) => {
            tracing::warn!(?error, "the accounts to sign out could not be read");
            failures += 1;
            Vec::new()
        }
    };
    if scope == WipeScope::WithMasterKey {
        names.push(SecretRef::master_key());
    }
    for name in &names {
        if let Err(error) = secrets.delete(name).await {
            tracing::warn!(?error, "a keychain entry could not be deleted");
            failures += 1;
        }
    }
    failures
}

/// The keychain entries of every account, including those whose removal
/// was begun and not finished: its sign-in, and its encryption key if it
/// has one.
async fn account_secrets(store: &dyn Store) -> pulse_core::CoreResult<Vec<SecretRef>> {
    let mut sign_ins: Vec<(AccountId, SecretRef)> = Vec::new();
    for account in store.accounts().await? {
        sign_ins.push((account.id, account.auth.secret().clone()));
    }
    for id in store.accounts_being_deleted().await? {
        if !sign_ins.iter().any(|(known, _)| *known == id) {
            sign_ins.push((id, SecretRef::for_account(id)));
        }
    }
    let mut names = Vec::new();
    for (id, sign_in) in sign_ins {
        names.push(sign_in);
        if store.own_key(id).await?.is_some() {
            names.push(SecretRef::for_encryption(id));
        }
    }
    Ok(names)
}

#[cfg(test)]
#[path = "wipe_tests.rs"]
mod tests;
