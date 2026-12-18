//! What the supervisor and the outbox worker share: which accounts may
//! send, which one is busy, and the wake-up signal.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use pulse_core::AccountId;
use tokio::sync::{Notify, watch};

/// What the supervisor and the worker share.
#[derive(Debug)]
pub(crate) struct OutboxShared {
    /// Accounts whose jobs may be worked on (started and not stopped).
    pub(crate) accounts: Mutex<HashSet<AccountId>>,
    /// The account whose job is being sent or checked right now.
    pub(crate) busy: watch::Sender<Option<AccountId>>,
    /// Wakes the worker: new job, account started, user's retry.
    pub(crate) wake: Notify,
}

impl OutboxShared {
    pub(crate) fn new() -> Self {
        Self {
            accounts: Mutex::default(),
            busy: watch::Sender::new(None),
            wake: Notify::new(),
        }
    }

    pub(crate) fn set_enabled(&self, account: AccountId, enabled: bool) {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        if enabled {
            accounts.insert(account);
        } else {
            accounts.remove(&account);
        }
    }

    /// Whether `account`'s jobs may be worked on.
    pub(crate) fn is_enabled(&self, account: AccountId) -> bool {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&account)
    }

    /// Marks `account`'s job as in flight until the guard is dropped:
    /// also when the task panics or is aborted mid-send, so
    /// [`Self::idle_for`] never waits for a task that is gone.
    pub(crate) fn mark_busy(self: &Arc<Self>, account: AccountId) -> BusyGuard {
        self.busy.send_replace(Some(account));
        BusyGuard {
            shared: self.clone(),
        }
    }

    /// Waits until no job of `account` is in flight. Call after
    /// disabling it, so none starts afterwards.
    pub(crate) async fn idle_for(&self, account: AccountId) {
        let mut busy = self.busy.subscribe();
        let _ = busy.wait_for(|current| *current != Some(account)).await;
    }

    /// The accounts whose jobs may be worked on now.
    pub(crate) fn enabled(&self) -> Vec<AccountId> {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .copied()
            .collect()
    }
}

/// Clears [`OutboxShared::busy`] when dropped.
pub(crate) struct BusyGuard {
    shared: Arc<OutboxShared>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.shared.busy.send_replace(None);
    }
}
