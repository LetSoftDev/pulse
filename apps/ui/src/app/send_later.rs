//! *Send later* over the facade (ADR 0022): asks when, then sends the
//! composer's message with that time.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::{ConversationId, Timestamp};

use super::composer;
use super::env::AppEnv;
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::WhenDialog;
use crate::view::send_later::{FIRST_TIME, send_later_view};

/// The open dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendingLater {
    /// The conversation whose composer it is about.
    pub chat: ConversationId,
    /// The day picked so far, as the date field gives it.
    pub day: String,
    /// The time picked, as the time field gives it.
    pub time: String,
}

/// *Send later* in the composer of `chat`.
pub fn ask(state: AppState, chat: ConversationId) {
    let mut open = state.sending_later;
    open.set(Some(SendingLater {
        chat,
        day: String::new(),
        time: FIRST_TIME.to_owned(),
    }));
}

/// Closes the dialog.
pub fn cancel(state: AppState) {
    let mut open = state.sending_later;
    open.set(None);
}

/// The date or the time field changed.
pub fn pick(state: AppState, change: impl FnOnce(&mut SendingLater)) {
    let mut open = state.sending_later;
    if let Some(open) = open.write().as_mut() {
        change(open);
    }
}

/// A time was chosen: the message is queued for it. Not tied to a pane, so
/// leaving it cannot cut the action short.
pub fn choose(env: &AppEnv, state: AppState, at: Timestamp, s: &'static Strings) {
    let mut open = state.sending_later;
    let Some(asked) = open.take() else {
        return;
    };
    let env = env.clone();
    spawn_forever(composer::send(env, asked.chat, Some(at), state, s));
}

/// The dialog, while one is open.
#[component]
pub fn SendLaterContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(open) = (state.sending_later)() else {
        return rsx! {};
    };
    let view = send_later_view(&open.day, &open.time, env.clock.now(), &env.time_zone, s);
    rsx! {
        WhenDialog {
            view,
            onchoose: move |at| choose(&env, state, at, s),
            onday: move |day| pick(state, |open| open.day = day),
            ontime: move |time| pick(state, |open| open.time = time),
            oncancel: move |()| cancel(state),
        }
    }
}
