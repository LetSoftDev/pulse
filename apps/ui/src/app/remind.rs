//! *Remind me…* over the facade (ADR 0021): asks when, puts the chat away.

use std::sync::Arc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::{ConversationId, CoreError, CoreResult, Timestamp};

use super::chat_actions;
use super::env::AppEnv;
use super::state::AppState;
use crate::context::use_strings;
use crate::i18n::{Strings, error_text};
use crate::screens::WhenDialog;
use crate::view::chat_rows::title_of;
use crate::view::remind::remind_view;

/// The open dialog. No `Debug`: it holds a chat's title.
#[derive(Clone, PartialEq, Eq)]
pub struct Reminding {
    /// The chat to put away.
    pub chat: ConversationId,
    /// Its title.
    pub title: String,
    /// The day picked so far, as the date field gives it.
    pub day: String,
}

/// *Remind me…* in a menu of `chat`.
///
/// # Errors
///
/// As the facade's `chat`.
pub async fn ask(
    pulse: Arc<dyn Pulse>,
    chat: ConversationId,
    state: AppState,
    s: &Strings,
) -> CoreResult<()> {
    let title = title_of(&pulse.chat(chat).await?, &state.book.peek());
    let mut open = state.reminding;
    open.set(Some(Reminding {
        chat,
        title: title.unwrap_or_else(|| s.no_subject.to_owned()),
        day: String::new(),
    }));
    Ok(())
}

/// Closes the dialog.
pub fn cancel(state: AppState) {
    let mut open = state.reminding;
    open.set(None);
}

/// The date field changed.
pub fn pick_day(state: AppState, day: String) {
    let mut open = state.reminding;
    if let Some(open) = open.write().as_mut() {
        open.day = day;
    }
}

/// A time was chosen: the chat goes away until then. Not tied to a pane, so
/// leaving it cannot cut the action short.
pub fn choose(env: &AppEnv, state: AppState, at: Timestamp, s: &'static Strings) {
    let mut open = state.reminding;
    let Some(asked) = open.take() else {
        return;
    };
    let pulse = env.pulse.clone();
    spawn_forever(async move {
        if let Err(error) = pulse.remind(asked.chat, at).await {
            let text = match &error {
                // The dialog stayed open past the time it offered.
                CoreError::Validation(_) => s.when_passed,
                error => error_text(s, error).headline,
            };
            chat_actions::report(state, asked.chat, text.to_owned());
        }
    });
}

/// The dialog, while one is open.
#[component]
pub fn RemindContainer() -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let Some(open) = (state.reminding)() else {
        return rsx! {};
    };
    let view = remind_view(&open.title, &open.day, env.clock.now(), &env.time_zone, s);
    rsx! {
        WhenDialog {
            view,
            onchoose: move |at| choose(&env, state, at, s),
            onday: move |day| pick_day(state, day),
            oncancel: move |()| cancel(state),
        }
    }
}
