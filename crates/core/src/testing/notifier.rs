//! A [`Notifier`] that records the notices it is given.

use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;

use crate::model::Notice;
use crate::ports::Notifier;
use crate::{ConversationId, CoreError, CoreResult};

/// Records every notice, for tests. Shows nothing.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    notices: Vec<Notice>,
    withdrawals: u32,
    withdrawn: Vec<ConversationId>,
    fail_next: Option<CoreError>,
}

impl RecordingNotifier {
    /// No notices yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The notices so far, oldest first. A notice whose `notify` failed
    /// is not among them.
    #[must_use]
    pub fn notices(&self) -> Vec<Notice> {
        self.lock().notices.clone()
    }

    /// How many times every notice was withdrawn (`withdraw_all`).
    #[must_use]
    pub fn withdrawals(&self) -> u32 {
        self.lock().withdrawals
    }

    /// The conversations whose notices were withdrawn (`withdraw`), in order.
    #[must_use]
    pub fn withdrawn(&self) -> Vec<ConversationId> {
        self.lock().withdrawn.clone()
    }

    /// The next `notify` fails with `error` (and records nothing).
    pub fn fail_next(&self, error: CoreError) {
        self.lock().fail_next = Some(error);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Notifier for RecordingNotifier {
    async fn notify(&self, notice: Notice) -> CoreResult<()> {
        let mut state = self.lock();
        if let Some(error) = state.fail_next.take() {
            return Err(error);
        }
        state.notices.push(notice);
        Ok(())
    }

    async fn withdraw(&self, conversations: &[ConversationId]) -> CoreResult<()> {
        self.lock().withdrawn.extend(conversations);
        Ok(())
    }

    async fn withdraw_all(&self) -> CoreResult<()> {
        self.lock().withdrawals += 1;
        Ok(())
    }
}
