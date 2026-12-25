//! An [`Unsubscriber`] that remembers what it was asked.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::model::UnsubscribeLink;
use crate::ports::Unsubscriber;
use crate::{CoreError, CoreResult};

/// Accepts every `https://` link whose host ends in `.example`; every
/// request succeeds until [`fail_with`](Self::fail_with).
#[derive(Debug, Default)]
pub struct FakeUnsubscriber {
    state: Mutex<State>,
    released: Notify,
}

#[derive(Debug, Default)]
struct State {
    asked: Vec<UnsubscribeLink>,
    failure: Option<CoreError>,
    held: bool,
}

impl FakeUnsubscriber {
    /// Nothing asked yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The addresses requests went to, in order.
    pub fn asked(&self) -> Vec<String> {
        self.state().asked.iter().map(|l| l.url.clone()).collect()
    }

    /// Every request fails with `error` from now on.
    pub fn fail_with(&self, error: CoreError) {
        self.state().failure = Some(error);
    }

    /// While `held`, requests that went out wait for their answer.
    pub fn hold(&self, held: bool) {
        self.state().held = held;
        self.released.notify_waiters();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Unsubscriber for FakeUnsubscriber {
    fn check(&self, link: &str) -> Option<UnsubscribeLink> {
        let host = link.strip_prefix("https://")?.split('/').next()?;
        host.ends_with(".example").then(|| UnsubscribeLink {
            url: link.to_owned(),
            host: host.to_owned(),
        })
    }

    async fn unsubscribe(&self, link: &UnsubscribeLink) -> CoreResult<()> {
        self.state().asked.push(link.clone());
        loop {
            // Created before the check, so a release in between is seen.
            let released = self.released.notified();
            if !self.state().held {
                break;
            }
            released.await;
        }
        self.state().failure.clone().map_or(Ok(()), Err)
    }
}
