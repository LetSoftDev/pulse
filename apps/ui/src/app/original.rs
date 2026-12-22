//! *Show original* over the facade (spec §3.2, plan U30): the message as
//! its sender wrote it, over the open conversation.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::MessageId;
use pulse_core::facade::Pulse;
use pulse_core::model::{EmbeddedImages, RemoteImages};

use super::env::AppEnv;
use super::state::AppState;
use crate::context::use_strings;
use crate::screens::OriginalPane;
use crate::view::original::{OriginalScreen, Pictures, embedded_missing, original_screen};

/// The original shown over the open conversation, and whether its remote
/// images load (this message, this time: never remembered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownOriginal {
    /// The message.
    pub message: MessageId,
    /// Its remote images.
    pub images: RemoteImages,
    /// How often the user asked again for the pictures inside it.
    pub retries: u32,
}

/// The message menu's *Show original*: remote images blocked.
pub fn show(state: AppState, message: MessageId) {
    let mut original = state.original;
    original.set(Some(ShownOriginal {
        message,
        images: RemoteImages::Blocked,
        retries: 0,
    }));
}

/// *Load remote images*: the core cleans the original again, keeping them.
pub fn load_images(state: AppState) {
    let mut original = state.original;
    if let Some(shown) = original.write().as_mut() {
        shown.images = RemoteImages::Allowed;
    }
}

/// *Try again*, after the pictures inside the message did not load.
pub fn retry_pictures(state: AppState) {
    let mut original = state.original;
    if let Some(shown) = original.write().as_mut() {
        shown.retries += 1;
    }
}

/// *Back* (also when another chat opens).
pub fn close(state: AppState) {
    let mut original = state.original;
    original.set(None);
}

/// The original's pane for [`AppState::original`]; `onsave` is the
/// conversation's *Save original*. One [`Shown`] per message, so a
/// message's pictures are dropped with its pane.
#[component]
pub fn OriginalContainer(onsave: EventHandler<MessageId>) -> Element {
    let state = use_context::<AppState>();
    // A loop over at most one: Dioxus compares keys only in lists, and
    // without the key another message would keep this one's pane state.
    rsx! {
        for shown in (state.original)() {
            Shown { key: "{shown.message}", message: shown.message, onsave }
        }
    }
}

/// The pane of `message`. The original shows at once; the pictures the
/// message carries are then fetched, and it is cleaned again with them.
/// Every change of [`AppState::original`] cleans it again, and asks for
/// pictures that are not here yet.
#[component]
fn Shown(message: MessageId, onsave: EventHandler<MessageId>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let embedded = use_signal(|| None::<EmbeddedImages>);
    let pictures = use_signal(Pictures::default);
    let pulse = env.pulse.clone();
    let loaded = use_resource(move || {
        let images = (state.original)().map_or(RemoteImages::Blocked, |shown| shown.images);
        let (pulse, given) = (pulse.clone(), embedded());
        async move {
            // Without the pictures yet, or with them, as far as they can be
            // shown: the line about them belongs to this view.
            let with_pictures = given.is_some();
            let given = given.unwrap_or_default();
            let view = pulse.original_message(message, images, given).await;
            let fetching = *pictures.peek() == Pictures::Loading;
            if embedded_missing(&view) > 0 && !with_pictures && !fetching {
                spawn(fetch(pulse, message, embedded, pictures));
            }
            (images, view, with_pictures)
        }
    });
    let screen = match &*loaded.read() {
        Some((images, view, true)) => original_screen(view, *images, Pictures::Loaded, s),
        Some((images, view, false)) => original_screen(view, *images, pictures(), s),
        None => OriginalScreen::default(),
    };
    rsx! {
        OriginalPane {
            document: screen.document,
            note: screen.note,
            remote_removed: screen.remote_removed,
            pictures: screen.pictures,
            notice: (state.notice)(),
            onback: move |()| close(state),
            onload_images: move |()| load_images(state),
            onload_pictures: move |()| retry_pictures(state),
            onsave: move |()| onsave.call(message),
        }
    }
}

/// Fetches the pictures inside `message` from the user's mail server,
/// into `embedded`; the original is then cleaned again.
async fn fetch(
    pulse: Arc<dyn Pulse>,
    message: MessageId,
    mut embedded: Signal<Option<EmbeddedImages>>,
    mut pictures: Signal<Pictures>,
) {
    pictures.set(Pictures::Loading);
    match pulse.embedded_images(message).await {
        Ok(images) => embedded.set(Some(images)),
        Err(_) => pictures.set(Pictures::Failed),
    }
}
