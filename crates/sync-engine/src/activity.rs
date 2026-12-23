//! The current state of each account's sync and of its outbox, announced on
//! change.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use pulse_core::AccountId;
use pulse_core::events::{CoreEvent, EventBus};
use pulse_core::model::{AccountActivity, SendingState};

/// What each sync worker is doing.
pub(crate) type ActivityBoard = Board<AccountActivity>;

/// Whether each account's mail can go out.
pub(crate) type SendingBoard = Board<SendingState>;

/// One state per account, shared by the supervisor (which answers for it)
/// and the workers (which set it). An account not on it has the default.
#[derive(Debug)]
pub(crate) struct Board<S> {
    states: Mutex<HashMap<AccountId, S>>,
    events: EventBus,
}

impl<S: Copy + Default + PartialEq> Board<S> {
    pub(crate) fn new(events: EventBus) -> Self {
        Self {
            states: Mutex::default(),
            events,
        }
    }

    pub(crate) fn get(&self, account: AccountId) -> S {
        self.lock().get(&account).copied().unwrap_or_default()
    }

    /// Records `state`; publishes `AccountStateChanged` if it changed.
    pub(crate) fn set(&self, account: AccountId, state: S) {
        let previous = self.lock().insert(account, state);
        if previous.unwrap_or_default() != state {
            self.events
                .publish(CoreEvent::AccountStateChanged { account });
        }
    }

    /// The accounts whose state is not the default.
    pub(crate) fn not_default(&self) -> Vec<AccountId> {
        self.lock()
            .iter()
            .filter(|(_, state)| **state != S::default())
            .map(|(account, _)| *account)
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<AccountId, S>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
