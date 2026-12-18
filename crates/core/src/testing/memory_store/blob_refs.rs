//! [`BlobRefRepo`] in memory.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use crate::ports::BlobRefRepo;
use crate::{AttachmentId, BlobId, CoreResult};

#[async_trait]
impl BlobRefRepo for InMemoryStore {
    async fn blobs_in_use(&self) -> CoreResult<Vec<BlobId>> {
        let state = self.lock();
        let attachments = state
            .messages
            .iter()
            .flat_map(|message| &message.attachments)
            .filter_map(|attachment| attachment.blob);
        let jobs = state.outbox.iter().map(|job| job.mime_blob);
        let drafts = state
            .drafts
            .iter()
            .flat_map(|draft| draft.attachments.iter().map(|file| file.blob));
        Ok(attachments.chain(jobs).chain(drafts).collect())
    }

    async fn evict_attachments(
        &self,
        max_bytes: u64,
        keep: &[AttachmentId],
    ) -> CoreResult<Vec<BlobId>> {
        let mut state = self.lock();
        // Kept ones first, then most recently used first, as the SQLite
        // store's running sum.
        let mut cached: Vec<_> = state
            .messages
            .iter()
            .flat_map(|message| &message.attachments)
            .filter(|attachment| attachment.blob.is_some())
            .map(|attachment| {
                let (bytes, used_at) = state
                    .cached
                    .get(&attachment.id)
                    .map_or((0, None), |(bytes, used_at)| (*bytes, Some(*used_at)));
                let pinned = keep.contains(&attachment.id);
                (
                    Reverse(pinned),
                    Reverse(used_at),
                    Reverse(attachment.id.to_string()),
                    attachment.id,
                    bytes,
                )
            })
            .collect();
        cached.sort();
        let mut kept: u64 = 0;
        let mut evicted = Vec::new();
        for (Reverse(pinned), _, _, id, bytes) in cached {
            kept = kept.saturating_add(bytes);
            if kept > max_bytes && !pinned {
                evicted.push(id);
            }
        }
        let mut blobs = Vec::new();
        for id in evicted {
            state.cached.remove(&id);
            if let Some(blob) = state
                .attachment_mut(id)
                .and_then(|attachment| attachment.blob.take())
            {
                blobs.push(blob);
            }
        }
        Ok(blobs)
    }
}
