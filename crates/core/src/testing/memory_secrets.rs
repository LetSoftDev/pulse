//! An in-memory [`SecretStore`].

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use crate::model::SecretRef;
use crate::ports::SecretStore;
use crate::{CoreError, CoreResult, Secret};

/// Keeps secrets in a map. `Debug` shows nothing of them.
#[derive(Default)]
pub struct InMemorySecretStore {
    state: Mutex<State>,
    /// Signalled when reads or writes are released ([`Self::hold_reads`],
    /// [`Self::hold_writes`]).
    released: tokio::sync::Notify,
}

#[derive(Default)]
struct State {
    secrets: HashMap<SecretRef, Secret>,
    denied: bool,
    held: bool,
    writes_held: bool,
    closed: bool,
}

impl InMemorySecretStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// While `denied`, every call fails with `Storage`, like a keychain
    /// whose access the user refused (spec §6).
    pub fn set_denied(&self, denied: bool) {
        self.state().denied = denied;
    }

    /// While `held`, `get` waits, like a keychain showing the user an
    /// access prompt; releasing lets the waiting reads go on.
    pub fn hold_reads(&self, held: bool) {
        self.state().held = held;
        self.released.notify_waiters();
    }

    /// While `held`, `put` waits before it writes, like a keychain call
    /// still running on another thread; releasing lets it go on.
    pub fn hold_writes(&self, held: bool) {
        self.state().writes_held = held;
        self.released.notify_waiters();
    }

    /// Whether no secret is stored: a failed sign-in left nothing behind.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.state().secrets.is_empty()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn allowed(&self) -> CoreResult<MutexGuard<'_, State>> {
        let state = self.state();
        if state.denied {
            return Err(CoreError::Storage("keychain access was denied".into()));
        }
        Ok(state)
    }
}

impl std::fmt::Debug for InMemorySecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InMemorySecretStore")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl SecretStore for InMemorySecretStore {
    async fn get(&self, name: &SecretRef) -> CoreResult<Option<Secret>> {
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.released.notified();
            if !self.state().held {
                break;
            }
            released.await;
        }
        Ok(self.allowed()?.secrets.get(name).cloned())
    }

    async fn put(&self, name: &SecretRef, secret: &Secret) -> CoreResult<()> {
        loop {
            let released = self.released.notified();
            if !self.state().writes_held {
                break;
            }
            released.await;
        }
        let mut state = self.allowed()?;
        if state.closed {
            return Err(CoreError::Storage("the keychain is closed".into()));
        }
        state.secrets.insert(name.clone(), secret.clone());
        Ok(())
    }

    async fn delete(&self, name: &SecretRef) -> CoreResult<()> {
        self.allowed()?.secrets.remove(name);
        Ok(())
    }

    fn close(&self) {
        self.state().closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::secret_store_contract_tests!(std::sync::Arc::new(InMemorySecretStore::new()));

    #[tokio::test]
    async fn denied_access_fails_every_call() {
        let store = InMemorySecretStore::new();
        store.set_denied(true);
        let name = SecretRef::master_key();
        assert!(matches!(store.get(&name).await, Err(CoreError::Storage(_))));
        store.set_denied(false);
        assert!(store.get(&name).await.unwrap().is_none());
    }
}
