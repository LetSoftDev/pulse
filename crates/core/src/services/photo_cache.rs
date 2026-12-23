//! The photo previews drawn last ([`AttachmentService`](super::AttachmentService)),
//! so going back to a chat draws nothing again.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::AttachmentId;
use crate::model::PhotoPreview;

/// How many previews are kept: some chats' worth, at most some tens of
/// megabytes.
const KEPT: usize = 200;

/// `None` for a file that turned out to be no picture.
type Entry = (AttachmentId, Option<PhotoPreview>);

/// The previews used last, newest at the back. In memory only.
#[derive(Default)]
pub(super) struct PhotoCache {
    entries: Mutex<VecDeque<Entry>>,
}

impl PhotoCache {
    /// What is known of `id`: nothing, that it is no picture
    /// (`Some(None)`), or its preview.
    pub(super) fn get(&self, id: AttachmentId) -> Option<Option<PhotoPreview>> {
        let mut entries = self.entries();
        let at = entries.iter().position(|(known, _)| *known == id)?;
        let entry = entries.remove(at)?;
        let preview = entry.1.clone();
        entries.push_back(entry);
        Some(preview)
    }

    /// Remembers what was drawn for `id`, forgetting the entry used
    /// longest ago when there are too many.
    pub(super) fn insert(&self, id: AttachmentId, preview: Option<PhotoPreview>) {
        let mut entries = self.entries();
        entries.retain(|(known, _)| *known != id);
        if entries.len() >= KEPT {
            entries.pop_front();
        }
        entries.push_back((id, preview));
    }

    fn entries(&self) -> MutexGuard<'_, VecDeque<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_used_longest_ago_goes_first() {
        let cache = PhotoCache::default();
        let ids: Vec<_> = (0..KEPT).map(|_| AttachmentId::new()).collect();
        for id in &ids {
            cache.insert(*id, None);
        }
        assert_eq!(cache.get(ids[0]), Some(None));

        cache.insert(AttachmentId::new(), None);

        assert_eq!(cache.get(ids[0]), Some(None), "it was just used");
        assert_eq!(cache.get(ids[1]), None);
    }
}
