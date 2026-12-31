//! The app lock (ADR 0041): when Pulse shows no mail, and who opens it.
//!
//! The core only says so; the UI shows its lock screen instead of the mail,
//! and [`NoticeService`](super::NoticeService) keeps notices silent about it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::events::{CoreEvent, EventBus};
use crate::model::{AppLock, AutoLock, OwnerAnswer};
use crate::ports::{Clock, Notifier, OwnerCheck, Store};
use crate::{CoreResult, Timestamp};

/// Holds whether Pulse is locked. One for the facade and the sync workers,
/// whose notices depend on it.
pub struct AppLockService {
    owner: Arc<dyn OwnerCheck>,
    store: Arc<dyn Store>,
    notifier: Arc<dyn Notifier>,
    clock: Arc<dyn Clock>,
    events: EventBus,
    state: Mutex<State>,
}

struct State {
    lock: AppLock,
    last_used: Timestamp,
}

impl State {
    /// Whether Pulse should have locked by `now`.
    fn is_overdue(&self, now: Timestamp) -> bool {
        let unused = now.duration_since(self.last_used);
        !self.lock.locked && self.lock.auto.after().is_some_and(|after| unused >= after)
    }
}

impl AppLockService {
    /// The lock at the start of Pulse: closed, unless `auto` (the stored
    /// choice) is off.
    #[must_use]
    pub fn new(
        owner: Arc<dyn OwnerCheck>,
        store: Arc<dyn Store>,
        notifier: Arc<dyn Notifier>,
        clock: Arc<dyn Clock>,
        events: EventBus,
        auto: AutoLock,
    ) -> Self {
        let state = State {
            lock: AppLock {
                auto,
                locked: auto != AutoLock::Off,
            },
            last_used: clock.now(),
        };
        Self {
            owner,
            store,
            notifier,
            clock,
            events,
            state: Mutex::new(state),
        }
    }

    /// The lock as it is now.
    #[must_use]
    pub fn current(&self) -> AppLock {
        self.state().lock
    }

    /// Closes the lock, if the user wants one, and takes back the notices
    /// shown so far: they quote mail. It is closed before the first `await`.
    ///
    /// # Errors
    ///
    /// What the notifier says; the lock is closed anyway.
    pub async fn lock(&self) -> CoreResult<()> {
        self.close_if(|_, _| true).await
    }

    /// The user did something in Pulse. If the time without use had already
    /// run out, that does not count: the lock closes.
    ///
    /// # Errors
    ///
    /// As [`lock`](Self::lock).
    pub async fn used(&self) -> CoreResult<()> {
        self.close_if(|state, now| {
            let overdue = state.is_overdue(now);
            if !overdue {
                state.last_used = now;
            }
            overdue
        })
        .await
    }

    /// Closes the lock if Pulse was not used for as long as the user chose,
    /// before the first `await` like [`lock`](Self::lock).
    ///
    /// # Errors
    ///
    /// As [`lock`](Self::lock).
    pub async fn lock_if_unused(&self) -> CoreResult<()> {
        self.close_if(|state, now| {
            // The clock was set back.
            state.last_used = state.last_used.min(now);
            state.is_overdue(now)
        })
        .await
    }

    /// Decides and closes in one step: an answer of the owner in between
    /// would be undone at once.
    async fn close_if(&self, due: impl FnOnce(&mut State, Timestamp) -> bool) -> CoreResult<()> {
        {
            let mut state = self.state();
            let due = due(&mut state, self.clock.now());
            if !due || state.lock.locked || state.lock.auto == AutoLock::Off {
                return Ok(());
            }
            state.lock.locked = true;
        }
        self.events.publish(CoreEvent::AppLockChanged);
        self.notifier.withdraw_all().await
    }

    /// Opens the lock once the system says that the user is the owner of the
    /// computer. Without a password on the computer it opens too: then there
    /// is nothing the lock could protect the mail from.
    ///
    /// # Errors
    ///
    /// What the check says; the lock stays closed.
    pub async fn unlock(&self, reason: &str) -> CoreResult<OwnerAnswer> {
        if !self.current().locked {
            return Ok(OwnerAnswer::Confirmed);
        }
        let answer = self.owner.confirm(reason).await?;
        if answer != OwnerAnswer::Refused {
            let auto = self.current().auto;
            self.open(auto);
        }
        Ok(answer)
    }

    /// Changes when Pulse locks, once the system says that the user is the
    /// owner of the computer. Without a password on the computer the lock can
    /// only be turned off.
    ///
    /// # Errors
    ///
    /// What the check says, or `Storage`; nothing changes then.
    pub async fn set_auto(&self, auto: AutoLock, reason: &str) -> CoreResult<OwnerAnswer> {
        let answer = self.owner.confirm(reason).await?;
        let allowed = match answer {
            OwnerAnswer::Confirmed => true,
            OwnerAnswer::Refused => false,
            OwnerAnswer::Unavailable => auto == AutoLock::Off,
        };
        if allowed {
            self.store.save_auto_lock(auto).await?;
            // It may have closed while the user thought about the question;
            // their answer opens it.
            self.open(auto);
        }
        Ok(answer)
    }

    fn open(&self, auto: AutoLock) {
        {
            let mut state = self.state();
            state.lock = AppLock {
                auto,
                locked: false,
            };
            state.last_used = self.clock.now();
        }
        self.events.publish(CoreEvent::AppLockChanged);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "app_lock_tests.rs"]
mod tests;
