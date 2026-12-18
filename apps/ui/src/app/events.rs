//! The core's event stream, turned into refreshes (plan decision 5).

use dioxus::prelude::*;

use super::env::AppEnv;
use super::state::AppState;
use crate::view::refresh::refresh_for;

/// Starts the task that reads the core's events for as long as the app
/// lives. A lagging stream yields `Resynced`, which refreshes everything.
pub fn use_core_events(env: &AppEnv, state: AppState) {
    let pulse = env.pulse.clone();
    use_hook(move || {
        let mut events = pulse.subscribe();
        spawn(async move {
            while let Some(event) = events.recv().await {
                state.refresh(refresh_for(event, state.open_conversation()));
            }
        })
    });
}
