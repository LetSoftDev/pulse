//! One download at a time per attachment, and the set of attachments
//! being downloaded, which the cache never evicts
//! ([`AttachmentService`](super::AttachmentService)).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::OwnedMutexGuard;

use crate::AttachmentId;

type Locks = HashMap<AttachmentId, Arc<tokio::sync::Mutex<()>>>;

/// A lock per attachment with a download running or waiting. An entry
/// lives while someone holds or waits for its lock, so the map holds
/// only the downloads in flight.
#[derive(Default)]
pub(super) struct DownloadLocks {
    locks: Arc<Mutex<Locks>>,
}

impl DownloadLocks {
    /// Waits until no other download of `id` runs. The attachment stays
    /// in [`Self::in_flight`] until the guard is dropped.
    pub(super) async fn lock(&self, id: AttachmentId) -> DownloadGuard {
        let lock = Arc::clone(lock_map(&self.locks).entry(id).or_default());
        DownloadGuard {
            id,
            locks: Arc::clone(&self.locks),
            _held: lock.lock_owned().await,
        }
    }

    /// The attachments being downloaded (or waiting to be).
    pub(super) fn in_flight(&self) -> Vec<AttachmentId> {
        let mut locks = lock_map(&self.locks);
        // An entry only the map refers to is left by a waiting download
        // that was cancelled after the holder had gone.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        locks.keys().copied().collect()
    }
}

/// Held for the whole download of one attachment.
pub(super) struct DownloadGuard {
    id: AttachmentId,
    locks: Arc<Mutex<Locks>>,
    _held: OwnedMutexGuard<()>,
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        let mut locks = lock_map(&self.locks);
        // Two references: the map's and this guard's. More means another
        // download of the attachment waits, and it needs the entry.
        if locks
            .get(&self.id)
            .is_some_and(|lock| Arc::strong_count(lock) <= 2)
        {
            locks.remove(&self.id);
        }
    }
}

fn lock_map(locks: &Mutex<Locks>) -> MutexGuard<'_, Locks> {
    locks.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_attachment_is_in_flight_while_its_guard_lives() {
        let locks = DownloadLocks::default();
        let id = AttachmentId::new();

        let guard = locks.lock(id).await;
        assert_eq!(locks.in_flight(), vec![id]);

        drop(guard);
        assert!(locks.in_flight().is_empty());
    }

    #[tokio::test]
    async fn a_waiting_download_keeps_the_entry() {
        let locks = DownloadLocks::default();
        let id = AttachmentId::new();
        let first = locks.lock(id).await;

        let (second, ()) = tokio::join!(locks.lock(id), async {
            tokio::task::yield_now().await;
            drop(first);
            assert_eq!(locks.in_flight(), vec![id], "the second one waits");
        });

        assert_eq!(locks.in_flight(), vec![id]);
        drop(second);
        assert!(locks.in_flight().is_empty());
    }
}
