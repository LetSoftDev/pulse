//! *Print…*: a message as the chat shows it, or as its sender laid it out.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::MessageId;
use pulse_core::model::RemoteImages;
use pulse_core::views::{MessageView, OriginalView};

use super::env::AppEnv;
use super::state::AppState;
use crate::i18n::Strings;
use crate::view::print;

/// What to print. No `Debug`: it holds mail.
#[derive(Clone)]
pub struct PrintRequest {
    /// The message.
    pub message: MessageId,
    /// Its original as it is shown, to print that and not the text.
    pub original: Option<(OriginalView, RemoteImages)>,
}

/// Prints messages of `messages`. macOS asks where to, or saves a PDF.
pub(super) fn handler(
    env: &AppEnv,
    state: AppState,
    messages: Signal<Vec<MessageView>>,
    s: &'static Strings,
) -> EventHandler<PrintRequest> {
    let env = env.clone();
    EventHandler::new(move |asked: PrintRequest| {
        let mut notice = state.notice;
        let tz = &env.time_zone;
        let document = messages
            .peek()
            .iter()
            .find(|view| view.message.id == asked.message)
            .and_then(|view| match &asked.original {
                Some((original, images)) => {
                    print::original(&view.message, (original, *images), tz, s)
                }
                None => Some(print::message(&view.message, tz, s)),
            });
        let Some(document) = document else {
            notice.set(Some(s.print_failed.to_owned()));
            return;
        };
        let printing = (env.platform.print)(document);
        // Not tied to the chat: the user may open another one meanwhile.
        spawn_forever(async move {
            if printing.await.is_err() {
                notice.set(Some(s.print_failed.to_owned()));
            } else if notice.peek().as_deref() == Some(s.print_failed) {
                notice.set(None);
            }
        });
    })
}

/// ⌘P: prints the original on the screen; a message of the chat has *Print…*
/// in its own menu, and the notice line says so.
pub(super) fn print_shown(state: AppState, s: &'static Strings) {
    if state.original.peek().is_some() {
        let mut asked = state.print_original;
        asked += 1;
    } else {
        let mut notice = state.notice;
        notice.set(Some(s.print_hint.to_owned()));
    }
}

/// Runs `print` for every ⌘P while the component is there.
pub(super) fn use_print_key(state: AppState, mut print: impl FnMut() + 'static) {
    let mut done = use_hook(|| CopyValue::new(*state.print_original.peek()));
    use_effect(move || {
        let asked = (state.print_original)();
        if *done.peek() != asked {
            done.set(asked);
            print();
        }
    });
}
