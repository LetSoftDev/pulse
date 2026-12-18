//! A [`WorkerControl`] that records what it was asked to do.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;

use crate::model::AccountActivity;
use crate::ports::WorkerControl;
use crate::{AccountId, CoreResult};

/// One call to [`RecordingWorkers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerCall {
    /// `start_account`.
    Start(AccountId),
    /// `stop_account`.
    Stop(AccountId),
    /// `sync_now`.
    SyncNow(Option<AccountId>),
    /// `wake_outbox`.
    WakeOutbox,
}

/// Records every call, for services' tests. Runs nothing.
#[derive(Debug, Default)]
pub struct RecordingWorkers {
    calls: Mutex<Vec<WorkerCall>>,
}

impl RecordingWorkers {
    /// No calls yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The calls so far, oldest first.
    #[must_use]
    pub fn calls(&self) -> Vec<WorkerCall> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record(&self, call: WorkerCall) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

#[async_trait]
impl WorkerControl for RecordingWorkers {
    async fn start_account(&self, account: AccountId) -> CoreResult<()> {
        self.record(WorkerCall::Start(account));
        Ok(())
    }

    async fn stop_account(&self, account: AccountId) -> CoreResult<()> {
        self.record(WorkerCall::Stop(account));
        Ok(())
    }

    fn sync_now(&self, account: Option<AccountId>) {
        self.record(WorkerCall::SyncNow(account));
    }

    fn wake_outbox(&self) {
        self.record(WorkerCall::WakeOutbox);
    }

    fn activity(&self, _account: AccountId) -> AccountActivity {
        AccountActivity::Stopped
    }
}
