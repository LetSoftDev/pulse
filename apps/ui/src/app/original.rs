//! *Show original* over the facade (spec §3.2, plan U30): the message as
//! its sender wrote it, over the open conversation.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::MessageId;
use pulse_core::facade::Pulse;
use pulse_core::model::{EmbeddedImages, RemoteImages};

use super::env::AppEnv;
use super::print::{PrintRequest, use_print_key};
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::OriginalPane;
use crate::view::original::{OriginalScreen, Pictures, embedded_missing, original_screen};

/// The original shown over the open conversation, and whether its remote
/// images load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownOriginal {
    /// The message.
    pub message: MessageId,
    /// What the user chose for its remote images since it opened; `None`:
    /// what is remembered for its sender.
    pub images: Option<RemoteImages>,
    /// How often the user asked again for the pictures inside it.
    pub retries: u32,
}

/// The message menu's *Show original*: remote images blocked, unless the
/// user chose to load them for this sender.
pub fn show(state: AppState, message: MessageId) {
    let mut original = state.original;
    original.set(Some(ShownOriginal {
        message,
        images: None,
        retries: 0,
    }));
}

/// *Load remote images*: the core cleans the original again, keeping them.
pub fn load_images(state: AppState) {
    let mut original = state.original;
    if let Some(shown) = original.write().as_mut() {
        shown.images = Some(RemoteImages::Allowed);
    }
}

/// *Always load from …* and *Stop loading*: remembers the choice for the
/// sender of `message`. *Stop loading* blocks this original at once,
/// saved or not; *Always load* shows the images only once the choice is
/// saved. If it cannot be saved, the notice line says so.
pub fn remember_images(
    env: &AppEnv,
    state: AppState,
    message: MessageId,
    images: RemoteImages,
    s: &'static Strings,
) {
    let pulse = env.pulse.clone();
    let mut notice = state.notice;
    notice.set(None);
    if images == RemoteImages::Blocked {
        choose(state, message, images);
    }
    // Not tied to the pane: leaving it must not drop the choice.
    spawn_forever(async move {
        match pulse.remember_sender_images(message, images).await {
            Ok(()) => choose(state, message, images),
            Err(_) => notice.set(Some(s.image_choice_not_saved.to_owned())),
        }
    });
}

/// Shows the original of `message` with `images`, unless another one is
/// open by now.
fn choose(state: AppState, message: MessageId, images: RemoteImages) {
    let mut original = state.original;
    if let Some(shown) = original.write().as_mut()
        && shown.message == message
    {
        shown.images = Some(images);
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
/// conversation's *Save original*, `onprint` its printing. One [`Shown`] per message, so a
/// message's pictures are dropped with its pane.
#[component]
pub fn OriginalContainer(
    onsave: EventHandler<MessageId>,
    onprint: EventHandler<PrintRequest>,
) -> Element {
    let state = use_context::<AppState>();
    // A loop over at most one: Dioxus compares keys only in lists, and
    // without the key another message would keep this one's pane state.
    rsx! {
        for shown in (state.original)() {
            Shown { key: "{shown.message}", message: shown.message, onsave, onprint }
        }
    }
}

/// The pane of `message`. The original shows at once; the pictures the
/// message carries are then fetched, and it is cleaned again with them.
/// Every change of [`AppState::original`] cleans it again, and asks for
/// pictures that are not here yet.
#[component]
fn Shown(
    message: MessageId,
    onsave: EventHandler<MessageId>,
    onprint: EventHandler<PrintRequest>,
) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let embedded = use_signal(|| None::<EmbeddedImages>);
    let pictures = use_signal(Pictures::default);
    let pulse = env.pulse.clone();
    let loaded = use_resource(move || {
        let chosen = (state.original)()
            .filter(|shown| shown.message == message)
            .and_then(|shown| shown.images);
        let (pulse, given) = (pulse.clone(), embedded());
        async move {
            // Unknown (an error) counts as "ask first".
            let sender = pulse.sender_images(message).await.ok().flatten();
            let remembered = sender.as_ref().map(|choice| choice.images);
            let images = chosen.or(remembered).unwrap_or_default();
            // Without the pictures yet, or with them, as far as they can be
            // shown: the line about them belongs to this view.
            let with_pictures = given.is_some();
            let given = given.unwrap_or_default();
            let view = pulse.original_message(message, images, given).await;
            let fetching = *pictures.peek() == Pictures::Loading;
            if embedded_missing(&view) > 0 && !with_pictures && !fetching {
                spawn(fetch(pulse, message, embedded, pictures));
            }
            (images, sender, view, with_pictures)
        }
    });
    // As it is on the screen: with the images that were loaded.
    let print = move || {
        if let Some((images, _, Ok(view), _)) = &*loaded.peek() {
            let original = Some((view.clone(), *images));
            onprint.call(PrintRequest { message, original });
        }
    };
    use_print_key(state, print);
    let screen = match &*loaded.read() {
        Some((images, sender, view, with_pictures)) => {
            let pictures = if *with_pictures {
                Pictures::Loaded
            } else {
                pictures()
            };
            original_screen(view, *images, sender.as_ref(), pictures, s)
        }
        None => OriginalScreen::default(),
    };
    rsx! {
        OriginalPane {
            document: screen.document,
            note: screen.note,
            remote: screen.remote,
            pictures: screen.pictures,
            notice: (state.notice)(),
            onback: move |()| close(state),
            onload_images: move |()| load_images(state),
            onremember: move |always| {
                let images = if always { RemoteImages::Allowed } else { RemoteImages::Blocked };
                remember_images(&env, state, message, images, s);
            },
            onload_pictures: move |()| retry_pictures(state),
            onprint: move |()| print(),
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
