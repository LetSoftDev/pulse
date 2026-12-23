//! The photo previews drawn last ([`AttachmentService`](super::AttachmentService)),
//! so going back to a chat draws nothing again.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::AttachmentId;
use crate::model::PhotoPreview;

/// How many previews are kept: some chats' worth.
const KEPT: usize = 200;

/// How much memory they may take: photos need a tenth of a megabyte each,
/// see-through pictures up to some megabytes.
const KEPT_BYTES: usize = 64 * 1024 * 1024;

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
    /// longest ago while there are too many or they are too large.
    pub(super) fn insert(&self, id: AttachmentId, preview: Option<PhotoPreview>) {
        let mut entries = self.entries();
        entries.retain(|(known, _)| *known != id);
        entries.push_back((id, preview));
        let mut bytes: usize = entries.iter().map(size).sum();
        while entries.len() > KEPT || bytes > KEPT_BYTES {
            let Some(oldest) = entries.pop_front() else {
                break;
            };
            bytes -= size(&oldest);
        }
    }

    fn entries(&self) -> MutexGuard<'_, VecDeque<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn size((_, preview): &Entry) -> usize {
    preview.as_ref().map_or(0, |preview| preview.bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ImageFormat;

    #[test]
    fn large_previews_push_older_ones_out() {
        let cache = PhotoCache::default();
        let ids = [(); 3].map(|()| AttachmentId::new());
        for id in ids {
            let preview = PhotoPreview {
                format: ImageFormat::Png,
                width: 1,
                height: 1,
                bytes: vec![0; KEPT_BYTES / 2].into(),
            };
            cache.insert(id, Some(preview));
        }
        assert_eq!(cache.get(ids[0]), None);
        assert!(cache.get(ids[1]).is_some() && cache.get(ids[2]).is_some());
    }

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
