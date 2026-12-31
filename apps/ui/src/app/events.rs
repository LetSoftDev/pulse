//! The core's event stream, turned into refreshes (plan decision 5),
//! and the progress of account removals (plan I15) and of sends.

use dioxus::prelude::*;
use pulse_core::events::CoreEvent;

use super::app_lock;
use super::env::AppEnv;
use super::state::AppState;
use crate::view::refresh::refresh_for;
use crate::view::removal::track_deletion;
use crate::view::uploads::Sent;

/// Starts the task that reads the core's events for as long as the app
/// lives. A lagging stream yields `Resynced`, which refreshes everything.
pub fn use_core_events(env: &AppEnv, state: AppState) {
    let pulse = env.pulse.clone();
    use_hook(move || {
        let mut events = pulse.subscribe();
        // The core may have read it before this window was there.
        let mut book = state.book;
        book.set(pulse.address_book());
        spawn(async move {
            while let Some(event) = events.recv().await {
                track(event, state);
                app_lock::follow(event, &*pulse, state);
                if matches!(event, CoreEvent::AddressBookChanged | CoreEvent::Resynced) {
                    book.set(pulse.address_book());
                }
                state.refresh(refresh_for(event, state.open_conversation()));
            }
        })
    });
}

/// Keeps the counts that are shown as they come.
fn track(event: CoreEvent, state: AppState) {
    let (mut removals, mut uploads) = (state.removals, state.uploads);
    match event {
        CoreEvent::AccountDeletion {
            account,
            deleted,
            total,
        } => track_deletion(&mut removals.write(), account, deleted, total),
        CoreEvent::OutboxProgress { job, sent, total } => {
            uploads.write().insert(job, Sent { sent, total });
        }
        // The attempt began or ended.
        CoreEvent::OutboxStatusChanged { job } if uploads.peek().contains_key(&job) => {
            uploads.write().remove(&job);
        }
        _ => {}
    }
}
