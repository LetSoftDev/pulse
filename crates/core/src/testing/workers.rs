//! A [`WorkerControl`] that records what it was asked to do.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;

use crate::model::{AccountActivity, SendingState};
use crate::ports::WorkerControl;
use crate::{AccountId, CoreError, CoreResult, OutboxJobId};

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
    /// `stop_send`.
    StopSend(OutboxJobId),
}

/// Records every call, for services' tests. Runs nothing.
#[derive(Debug, Default)]
pub struct RecordingWorkers {
    calls: Mutex<Vec<WorkerCall>>,
    start_error: Mutex<Option<CoreError>>,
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

    /// The next `start_account` records its call, then fails with `error`
    /// (as the supervisor does while shutting down).
    pub fn fail_next_start(&self, error: CoreError) {
        *self
            .start_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(error);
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
        let error = self
            .start_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        error.map_or(Ok(()), Err)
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

    async fn stop_send(&self, job: OutboxJobId) {
        self.record(WorkerCall::StopSend(job));
    }

    fn activity(&self, _account: AccountId) -> AccountActivity {
        AccountActivity::Stopped
    }

    fn sending(&self, _account: AccountId) -> SendingState {
        SendingState::Ready
    }
}
