//! An [`Unsubscriber`] that remembers what it was asked.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use crate::model::UnsubscribeLink;
use crate::ports::Unsubscriber;
use crate::{CoreError, CoreResult};

/// Accepts every `https://` link whose host ends in `.example`; every
/// request succeeds until [`fail_with`](Self::fail_with).
#[derive(Debug, Default)]
pub struct FakeUnsubscriber {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    asked: Vec<UnsubscribeLink>,
    failure: Option<CoreError>,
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
        let mut state = self.state();
        state.asked.push(link.clone());
        state.failure.clone().map_or(Ok(()), Err)
    }
}
