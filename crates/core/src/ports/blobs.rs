//! Encrypted file storage for attachments and outbox MIME (spec §6).

use async_trait::async_trait;

use crate::{BlobId, CoreResult};

/// Stores byte blobs. Implementations encrypt at rest; the core never sees
/// how. Contract: `pulse_core::testing::contract::blobs`.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Stores `bytes` under a new id.
    async fn put(&self, bytes: &[u8]) -> CoreResult<BlobId>;
    /// The bytes; `NotFound` if missing, `Storage` if corrupted or tampered.
    async fn get(&self, id: BlobId) -> CoreResult<Vec<u8>>;
    /// Removes the blob. Deleting a missing blob is not an error.
    async fn delete(&self, id: BlobId) -> CoreResult<()>;
    /// Stored bytes, for the cache limit (FR-06).
    async fn usage_bytes(&self) -> CoreResult<u64>;
    /// The ids of every stored blob, in no order. Files that are not
    /// blobs (temporary files, other names) are not listed.
    async fn ids(&self) -> CoreResult<Vec<BlobId>>;
}
