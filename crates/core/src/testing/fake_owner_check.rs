//! An [`OwnerCheck`] that answers what a test tells it to.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::events::EventBus;
use crate::model::{AutoLock, OwnerAnswer};
use crate::ports::{OwnerCheck, Store};
use crate::services::AppLockService;
use crate::testing::{FixedClock, RecordingNotifier};
use crate::{CoreError, CoreResult, Timestamp};

/// For what needs an app lock and has nothing to do with one: it is off.
#[must_use]
pub fn no_app_lock(store: Arc<dyn Store>) -> Arc<AppLockService> {
    Arc::new(AppLockService::new(
        Arc::new(FakeOwnerCheck::new()),
        store,
        Arc::new(RecordingNotifier::new()),
        Arc::new(FixedClock::new(Timestamp::from_millis(0))),
        EventBus::default(),
        AutoLock::Off,
    ))
}

/// Confirms, until told otherwise.
#[derive(Debug, Default)]
pub struct FakeOwnerCheck {
    state: Mutex<State>,
    released: Notify,
}

#[derive(Debug, Default)]
struct State {
    answer: Option<OwnerAnswer>,
    reasons: Vec<String>,
    held: bool,
    fail_next: Option<CoreError>,
}

impl FakeOwnerCheck {
    /// Confirms whoever is asked.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What it answers from now on.
    pub fn answer(&self, answer: OwnerAnswer) {
        self.state().answer = Some(answer);
    }

    /// The next question fails with `error`.
    pub fn fail_next(&self, error: CoreError) {
        self.state().fail_next = Some(error);
    }

    /// The user thinks about it until [`release`](Self::release).
    pub fn hold(&self) {
        self.state().held = true;
    }

    /// Ends [`hold`](Self::hold).
    pub fn release(&self) {
        self.state().held = false;
        self.released.notify_one();
    }

    /// What the user was asked for, oldest first.
    #[must_use]
    pub fn reasons(&self) -> Vec<String> {
        self.state().reasons.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl OwnerCheck for FakeOwnerCheck {
    async fn confirm(&self, reason: &str) -> CoreResult<OwnerAnswer> {
        self.state().reasons.push(reason.to_owned());
        while self.state().held {
            self.released.notified().await;
        }
        let mut state = self.state();
        match state.fail_next.take() {
            Some(error) => Err(error),
            None => Ok(state.answer.unwrap_or(OwnerAnswer::Confirmed)),
        }
    }
}
