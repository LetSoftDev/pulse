//! An in-memory [`BlobStore`].

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::ports::BlobStore;
use crate::{BlobId, CoreError, CoreResult};

/// Keeps blobs in a map. No encryption: test use only. `Debug` omits the
/// contents, which are attachments and outgoing mail.
#[derive(Default)]
pub struct InMemoryBlobStore {
    blobs: Mutex<HashMap<BlobId, Vec<u8>>>,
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
