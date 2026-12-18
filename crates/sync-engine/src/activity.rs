//! The current [`AccountActivity`] of each account, announced on change.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use pulse_core::AccountId;
use pulse_core::events::{CoreEvent, EventBus};
use pulse_core::model::AccountActivity;

/// Shared by the supervisor (which answers `activity`) and the workers
/// (which set it).
#[derive(Debug)]
pub(crate) struct ActivityBoard {
    states: Mutex<HashMap<AccountId, AccountActivity>>,
    events: EventBus,
}

impl ActivityBoard {
    pub(crate) fn new(events: EventBus) -> Self {
        Self {
            states: Mutex::default(),
            events,
        }
    }

    pub(crate) fn get(&self, account: AccountId) -> AccountActivity {
        self.lock().get(&account).copied().unwrap_or_default()
    }

    /// Records `activity`; publishes `AccountStateChanged` if it changed.
    pub(crate) fn set(&self, account: AccountId, activity: AccountActivity) {
        let previous = self.lock().insert(account, activity);
        if previous.unwrap_or_default() != activity {
            self.events
                .publish(CoreEvent::AccountStateChanged { account });
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<AccountId, AccountActivity>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
