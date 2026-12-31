//! The names and photos of the user's address book over the facade (ADR 0037):
//! when they are read, and the switch.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use pulse_core::model::BookAccess;

use super::env::AppEnv;
use super::settings;
use super::state::AppState;
use crate::context::use_window_focus;

/// The book is not read more often than this by itself, in milliseconds.
const READ_AGAIN_AFTER: i64 = 60_000;

/// Reads the book when Pulse starts and when the user comes back to its window:
/// they may have changed a card. What is new comes as an event.
pub(super) fn use_address_book(env: &AppEnv, state: AppState) {
    let focus = use_window_focus();
    let env = env.clone();
    use_effect(move || {
        let focused = focus.is_none_or(|focused| focused());
        let now = env.clock.now().as_millis();
        let wait = state.book_asked.peek().is_some_and(|last| {
            // Somebody who was refused may come from allowing it.
            let refused = *state.book_access.peek() == Some(BookAccess::Refused);
            !focused || (!refused && now - last < READ_AGAIN_AFTER)
        });
        if !wait {
            spawn(read(env.clone(), state));
        }
    });
}

/// The switch in Settings. When it is turned on for the first time, macOS asks
/// the user; they may have left Settings by the time they answer.
pub(super) fn switch(env: AppEnv, state: AppState, on: bool) {
    spawn_forever(async move {
        settings::change(env.pulse.clone(), state, move |settings| {
            settings.show_contacts = on;
        })
        .await;
        read(env, state).await;
    });
}

/// Best effort: what was read before stays if it fails.
async fn read(env: AppEnv, state: AppState) {
    let (mut asked, mut shown) = (state.book_asked, state.book_access);
    asked.set(Some(env.clock.now().as_millis()));
    if let Ok(access) = env.pulse.read_address_book().await {
        shown.set(Some(access));
    }
}

#[cfg(test)]
#[path = "address_book_tests.rs"]
mod tests;
