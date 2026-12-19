//! *Show original* over the facade (spec §3.2, plan U30): the message as
//! its sender wrote it, over the open conversation.

use dioxus::prelude::*;
use pulse_core::MessageId;
use pulse_core::model::RemoteImages;

use super::env::AppEnv;
use super::state::AppState;
use crate::context::use_strings;
use crate::screens::OriginalPane;
use crate::view::original::{OriginalScreen, original_screen};

/// The original shown over the open conversation, and whether its remote
/// images load (this message, this time: never remembered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownOriginal {
    /// The message.
    pub message: MessageId,
    /// Its remote images.
    pub images: RemoteImages,
}

/// The message menu's *Show original*: remote images blocked.
pub fn show(state: AppState, message: MessageId) {
    let mut original = state.original;
    original.set(Some(ShownOriginal {
        message,
        images: RemoteImages::Blocked,
    }));
}

/// *Load remote images*: the core cleans the original again, keeping them.
pub fn load_images(state: AppState) {
    let mut original = state.original;
    if let Some(shown) = original.write().as_mut() {
        shown.images = RemoteImages::Allowed;
    }
}

/// *Back* (also when another chat opens).
pub fn close(state: AppState) {
    let mut original = state.original;
    original.set(None);
}

/// The original's pane for [`AppState::original`]; `onsave` is the
/// conversation's *Save original*.
#[component]
pub fn OriginalContainer(onsave: EventHandler<MessageId>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let pulse = env.pulse.clone();
    let loaded = use_resource(move || {
        let shown = (state.original)();
        let pulse = pulse.clone();
        async move {
            let shown = shown?;
            let view = pulse.original_message(shown.message, shown.images).await;
            Some((shown.images, view))
        }
    });
    let Some(shown) = (state.original)() else {
        return rsx! {};
    };
    let screen = match &*loaded.read() {
        Some(Some((images, view))) => original_screen(view, *images, s),
        _ => OriginalScreen::default(),
    };
    rsx! {
        OriginalPane {
            document: screen.document,
            note: screen.note,
            remote_removed: screen.remote_removed,
            notice: (state.notice)(),
            onback: move |()| close(state),
            onload_images: move |()| load_images(state),
            onsave: move |()| onsave.call(shown.message),
        }
    }
}
