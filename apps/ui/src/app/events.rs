//! The core's event stream, turned into refreshes (plan decision 5),
//! and the progress of account removals (plan I15).

use dioxus::prelude::*;
use pulse_core::events::CoreEvent;

use super::env::AppEnv;
use super::state::AppState;
use crate::view::refresh::refresh_for;
use crate::view::removal::track_deletion;

/// Starts the task that reads the core's events for as long as the app
/// lives. A lagging stream yields `Resynced`, which refreshes everything.
pub fn use_core_events(env: &AppEnv, state: AppState) {
    let pulse = env.pulse.clone();
    use_hook(move || {
        let mut events = pulse.subscribe();
        spawn(async move {
            while let Some(event) = events.recv().await {
                if let CoreEvent::AccountDeletion {
                    account,
                    deleted,
                    total,
                } = event
                {
                    let mut removals = state.removals;
                    track_deletion(&mut removals.write(), account, deleted, total);
                }
                state.refresh(refresh_for(event, state.open_conversation()));
            }
        })
    });
}
