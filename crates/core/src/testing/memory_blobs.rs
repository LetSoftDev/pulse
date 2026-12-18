//! An in-memory [`BlobStore`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::{Notify, watch};

use async_trait::async_trait;

use crate::ports::BlobStore;
use crate::{BlobId, CoreError, CoreResult};

/// Keeps blobs in a map. No encryption: test use only. `Debug` omits the
/// contents, which are attachments and outgoing mail.
#[derive(Default)]
pub struct InMemoryBlobStore {
    blobs: Mutex<HashMap<BlobId, Vec<u8>>>,
    /// Set by [`InMemoryBlobStore::pause_gets`] until released.
    gate: Mutex<Option<Arc<Gate>>>,
}

/// Holds `get` calls back; see [`InMemoryBlobStore::pause_gets`].
#[derive(Debug)]
pub struct GetGate {
    gate: Arc<Gate>,
}

#[derive(Debug)]
struct Gate {
    /// Becomes `true` on release.
    open: watch::Sender<bool>,
    /// Fired when a `get` starts waiting.
    parked: Notify,
}

impl GetGate {
    /// Waits until a `get` is held at the gate.
    pub async fn parked(&self) {
        self.gate.parked.notified().await;
    }

    /// Lets every held `get` (and later ones) through. A held `get` looks
    /// its blob up only now, so a test sees what happened meanwhile.
    pub fn release(&self) {
        self.gate.open.send_replace(true);
    }
}

impl std::fmt::Debug for InMemoryBlobStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InMemoryBlobStore").finish_non_exhaustive()
    }
}

impl InMemoryBlobStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many blobs are stored: lets tests check that nothing was left
    /// behind.
    #[must_use]
    pub fn count(&self) -> usize {
        self.blobs().len()
    }

    /// Holds every `get` until [`GetGate::release`]: lets a test run
    /// something while a reader is between deciding to read a blob and
    /// reading it.
    #[must_use]
    pub fn pause_gets(&self) -> GetGate {
        let (open, _) = watch::channel(false);
        let gate = Arc::new(Gate {
            open,
            parked: Notify::new(),
        });
        *self
            .gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(gate.clone());
        GetGate { gate }
    }

    async fn wait_at_gate(&self) {
        let gate = self
            .gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(gate) = gate {
            let mut open = gate.open.subscribe();
            if !*open.borrow() {
                gate.parked.notify_one();
                // The sender lives in `gate`, so this ends with `release`.
                let _ = open.wait_for(|open| *open).await;
            }
        }
    }

    fn blobs(&self) -> std::sync::MutexGuard<'_, HashMap<BlobId, Vec<u8>>> {
        self.blobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[async_trait]
impl BlobStore for InMemoryBlobStore {
    async fn ids(&self) -> CoreResult<Vec<BlobId>> {
        Ok(self.blobs().keys().copied().collect())
    }

    async fn put(&self, bytes: &[u8]) -> CoreResult<BlobId> {
        let id = BlobId::new();
        self.blobs().insert(id, bytes.to_vec());
        Ok(id)
    }

    async fn get(&self, id: BlobId) -> CoreResult<Vec<u8>> {
        self.wait_at_gate().await;
        self.blobs()
            .get(&id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("blob".into()))
    }

    async fn delete(&self, id: BlobId) -> CoreResult<()> {
        self.blobs().remove(&id);
        Ok(())
    }

    async fn usage_bytes(&self) -> CoreResult<u64> {
        let total: usize = self.blobs().values().map(Vec::len).sum();
        Ok(u64::try_from(total).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::blob_store_contract_tests!(std::sync::Arc::new(InMemoryBlobStore::new()));

    #[test]
    fn debug_never_shows_blob_contents() {
        let store = InMemoryBlobStore::new();
        let id = BlobId::new();
        store.blobs().insert(id, b"Subject: secret plans".to_vec());
        let debug = format!("{store:?}");
        // A derived `Debug` prints the bytes as numbers ("S" = 83, "u" = 117).
        assert!(!debug.contains("83, 117"), "{debug}");
        assert!(!debug.contains(&id.to_string()), "{debug}");
        assert_eq!(debug, "InMemoryBlobStore { .. }");
    }
}
