//! A click on a system notification opens its conversation.

use dioxus::prelude::*;
use pulse_core::CoreError;
use pulse_core::facade::Pulse;

use super::env::AppEnv;
use super::state::AppState;
use super::{chats, original};

async fn until_unlocked(pulse: &dyn Pulse) {
    let mut events = pulse.subscribe();
    while pulse.app_lock().locked {
        if events.recv().await.is_none() {
            return;
        }
    }
}

/// Starts the task that opens the conversation of each clicked
/// notification for as long as the app lives, once Pulse is unlocked. A click made before the
/// app was ready (it started Pulse) is waiting in the channel.
pub fn use_notice_clicks(env: &AppEnv, state: AppState) {
    let env = env.clone();
    use_hook(move || {
        let mut clicks = env.platform.notice_clicks.clone();
        let wiping = move || state.wipe.peek().is_open();
        spawn(async move {
            while clicks.changed().await.is_ok() {
                // Whoever clicks while Pulse is locked must not even close
                // what is open. The last click counts.
                until_unlocked(&*env.pulse).await;
                // A notice about several conversations: showing the window
                // (the client does that) is all there is to do.
                let Some(id) = *clicks.borrow_and_update() else {
                    continue;
                };
                // No facade call starts while the wipe's dialog is open.
                if wiping() {
                    continue;
                }
                // The system may still show notices of a chat that is gone
                // (its account was removed): then the click only brings
                // Pulse to the front, and what is open stays.
                let found = env.pulse.chat(id).await;
                if matches!(found, Err(CoreError::NotFound(_))) || wiping() {
                    continue;
                }
                chats::open(state, id);
                // Also when the chat was open already, under an original.
                original::close(state);
            }
        })
    });
}
