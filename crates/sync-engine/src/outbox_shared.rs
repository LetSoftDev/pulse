//! What the supervisor and the outbox worker share: which accounts may
//! send, which one is busy, and the wake-up signal.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use pulse_core::events::EventBus;
use pulse_core::model::SendingState;
use pulse_core::ports::SendAttempt;
use pulse_core::{AccountId, OutboxJobId};
use tokio::sync::{Notify, watch};

use crate::activity::SendingBoard;

/// What the supervisor and the worker share.
#[derive(Debug)]
pub(crate) struct OutboxShared {
    /// Accounts whose jobs may be worked on (started and not stopped).
    pub(crate) accounts: Mutex<HashSet<AccountId>>,
    /// The account whose job is being sent or checked right now.
    pub(crate) busy: watch::Sender<Option<AccountId>>,
    /// The submission in flight, for whoever wants to stop it.
    sending: watch::Sender<Option<(OutboxJobId, Arc<SendAttempt>)>>,
    /// Paused accounts whose pause is to end now ([`Self::resume`]).
    resumed: Mutex<HashSet<AccountId>>,
    /// Why an account's mail waits, for the account list.
    pub(crate) state: SendingBoard,
    /// Wakes the worker: new job, account started, user's retry.
    pub(crate) wake: Notify,
}

impl OutboxShared {
    pub(crate) fn new(events: EventBus) -> Self {
        Self {
            accounts: Mutex::default(),
            busy: watch::Sender::new(None),
            sending: watch::Sender::new(None),
            resumed: Mutex::default(),
            state: SendingBoard::new(events),
            wake: Notify::new(),
        }
    }

    pub(crate) fn set_enabled(&self, account: AccountId, enabled: bool) {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        if enabled {
            accounts.insert(account);
        } else {
            accounts.remove(&account);
            self.state.set(account, SendingState::Ready);
        }
    }

    /// Ends the pause of `account`, if it has one, and wakes the worker: the
    /// user signed in again or asked for a sync.
    pub(crate) fn resume(&self, account: AccountId) {
        self.resumed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account);
        self.wake.notify_one();
    }

    /// The accounts [`Self::resume`] named since the last call.
    pub(crate) fn take_resumed(&self) -> HashSet<AccountId> {
        std::mem::take(&mut *self.resumed.lock().unwrap_or_else(PoisonError::into_inner))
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

    /// Makes `attempt` at `job` one that [`Self::stop_send`] finds, until
    /// the guard is dropped (also by a panic or an abort).
    pub(crate) fn mark_sending(
        self: &Arc<Self>,
        job: OutboxJobId,
        attempt: Arc<SendAttempt>,
    ) -> SendingGuard {
        self.sending.send_replace(Some((job, attempt)));
        SendingGuard {
            shared: self.clone(),
        }
    }

    /// Stops the attempt at `job`, if there is one and it is not too
    /// late, and waits until its result is stored.
    pub(crate) async fn stop_send(&self, job: OutboxJobId) {
        let mut sending = self.sending.subscribe();
        let stopped = sending
            .borrow_and_update()
            .as_ref()
            .is_some_and(|(id, attempt)| *id == job && attempt.stop());
        if stopped {
            let _ = sending
                .wait_for(|now| now.as_ref().is_none_or(|(id, _)| *id != job))
                .await;
        }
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

/// Clears [`OutboxShared::sending`] when dropped.
pub(crate) struct SendingGuard {
    shared: Arc<OutboxShared>,
}

impl Drop for SendingGuard {
    fn drop(&mut self) {
        self.shared.sending.send_replace(None);
    }
}
