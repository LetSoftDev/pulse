//! The photo previews of the open conversation's draft (ADR 0017): asked for
//! as soon as the files are there, and dropped with the conversation. Those
//! of its messages are in [`previews`](super::previews).

use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::BlobId;
use pulse_core::facade::Pulse;
use pulse_core::model::DraftAttachment;

use super::state::AppState;
use crate::view::photos::{PhotoState, PhotoView};

/// The previews of the composer's files, by blob. A photo without one yet
/// shows as a file.
pub(super) fn use_draft_photos(
    pulse: Arc<dyn Pulse>,
    state: AppState,
) -> Signal<HashMap<BlobId, PhotoState>> {
    let photos = use_signal(HashMap::<BlobId, PhotoState>::new);
    // Only a change of the files counts, not every letter typed.
    let files = use_memo(move || state.composer.read().files.clone());
    use_effect(move || {
        let wanted: Vec<DraftAttachment> = {
            let known = photos.peek();
            let files = files.read();
            let new = files.iter().filter(|file| file.is_photo());
            new.filter(|file| !known.contains_key(&file.blob))
                .cloned()
                .collect()
        };
        let (pulse, mut photos) = (pulse.clone(), photos);
        if wanted.is_empty() {
            return;
        }
        photos
            .write()
            .extend(wanted.iter().map(|file| (file.blob, PhotoState::Awaited)));
        spawn(async move {
            for file in wanted {
                let blob = file.blob;
                let preview = pulse.draft_photo_preview(file).await.ok().flatten();
                let shown = preview.map_or(PhotoState::None, |preview| {
                    PhotoState::Ready(PhotoView::from(&preview))
                });
                photos.write().insert(blob, shown);
            }
        });
    });
    photos
}
