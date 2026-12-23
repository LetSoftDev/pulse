//! The photo previews of the open conversation and of its draft (ADR
//! 0017): asked for as soon as the messages are there, newest first, and
//! dropped with the conversation.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::DraftAttachment;
use pulse_core::views::MessageView;
use pulse_core::{AttachmentId, BlobId, MessageId};

use super::state::AppState;
use crate::view::photos::{PhotoState, PhotoView, Photos};

/// The previews of the photos in `messages`. A message is asked for once;
/// if its photos could not be had now (Pulse is offline), they show as
/// files and are asked for again when the conversation next changes.
pub(super) fn use_photos(
    pulse: Arc<dyn Pulse>,
    messages: Signal<Vec<MessageView>>,
) -> Signal<Photos> {
    let photos = use_signal(Photos::new);
    let mut asked = use_hook(|| CopyValue::new(HashSet::<MessageId>::new()));
    use_effect(move || {
        let wanted: Vec<(MessageId, Vec<AttachmentId>)> = messages
            .read()
            .iter()
            .rev()
            .map(|view| (view.message.id, photos_of(view)))
            .filter(|(id, files)| !files.is_empty() && asked.write().insert(*id))
            .collect();
        if wanted.is_empty() {
            return;
        }
        spawn(load(pulse.clone(), wanted, photos, asked));
    });
    photos
}

fn photos_of(view: &MessageView) -> Vec<AttachmentId> {
    let attachments = view.message.attachments.iter();
    attachments
        .filter(|file| file.meta.is_photo())
        .map(|file| file.id)
        .collect()
}

/// Asks for one message after another: they share one connection anyway.
async fn load(
    pulse: Arc<dyn Pulse>,
    wanted: Vec<(MessageId, Vec<AttachmentId>)>,
    mut photos: Signal<Photos>,
    mut asked: CopyValue<HashSet<MessageId>>,
) {
    for (message, files) in wanted {
        let answer = pulse.photo_previews(message).await;
        if answer.is_err() {
            asked.write().remove(&message);
        }
        let mut previews = answer.unwrap_or_default();
        let mut photos = photos.write();
        for file in files {
            let preview = previews.remove(&file);
            photos.insert(file, preview.as_ref().map(PhotoView::from));
        }
    }
}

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
