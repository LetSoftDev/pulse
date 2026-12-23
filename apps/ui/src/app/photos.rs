//! The photo previews of the open conversation and of its draft (ADR
//! 0017): asked for as soon as the messages are there, newest first, and
//! dropped with the conversation.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::DraftAttachment;
use pulse_core::views::MessageView;
use pulse_core::{AttachmentId, BlobId, CoreError, MessageId};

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
        let wanted: Vec<Wanted> = messages
            .read()
            .iter()
            .rev()
            .filter_map(Wanted::of)
            .filter(|wanted| asked.write().insert(wanted.message))
            .collect();
        if wanted.is_empty() {
            return;
        }
        spawn(load(pulse.clone(), wanted, photos, asked));
    });
    photos
}

/// The photos of one message.
struct Wanted {
    message: MessageId,
    photos: Vec<AttachmentId>,
    /// All of them are downloaded: the server is not needed.
    here: bool,
}

impl Wanted {
    /// `None` for a message without photos.
    fn of(view: &MessageView) -> Option<Self> {
        let attachments = view.message.attachments.iter();
        let photos: Vec<_> = attachments.filter(|file| file.meta.is_photo()).collect();
        (!photos.is_empty()).then(|| Self {
            message: view.message.id,
            here: photos.iter().all(|file| file.blob.is_some()),
            photos: photos.iter().map(|file| file.id).collect(),
        })
    }
}

/// Asks for one message after another: they share one connection anyway.
/// Once the server is out of reach or refuses the sign-in it is left alone:
/// every further message would try to sign in again, and many refused
/// sign-ins can get the account locked.
async fn load(
    pulse: Arc<dyn Pulse>,
    wanted: Vec<Wanted>,
    mut photos: Signal<Photos>,
    mut asked: CopyValue<HashSet<MessageId>>,
) {
    let mut server_down = false;
    for wanted in wanted {
        let answer = if server_down && !wanted.here {
            None
        } else {
            match pulse.photo_previews(wanted.message).await {
                Ok(previews) => Some(previews),
                Err(error) => {
                    server_down |= matches!(error, CoreError::Network(_) | CoreError::Auth(_));
                    None
                }
            }
        };
        if answer.is_none() {
            asked.write().remove(&wanted.message);
        }
        let mut previews = answer.unwrap_or_default();
        let mut photos = photos.write();
        for photo in wanted.photos {
            let preview = previews.remove(&photo);
            photos.insert(photo, preview.as_ref().map(PhotoView::from));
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
