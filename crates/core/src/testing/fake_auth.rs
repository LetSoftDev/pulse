//! A scripted [`Authenticator`].

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::watch;

use crate::model::{ProviderKind, TokenResponse};
use crate::ports::Authenticator;
use crate::{CoreError, CoreResult, EmailAddress, Secret};

/// Answers `authorize` and `refresh` from a queue of scripted results, in
/// order, and records the refresh tokens it was given. An empty queue
/// answers `Auth`. Supports every provider but `Generic` unless told
/// otherwise.
#[derive(Default)]
pub struct FakeAuthenticator {
    state: Mutex<State>,
    /// The browser stays open: `authorize` waits.
    unanswered: watch::Sender<bool>,
}

#[derive(Default)]
struct State {
    responses: VecDeque<CoreResult<TokenResponse>>,
    unsupported: Vec<ProviderKind>,
    refresh_tokens: Vec<Secret>,
    authorizations: usize,
}

impl FakeAuthenticator {
    /// A fake with nothing scripted.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A token response, for scripting.
    #[must_use]
    pub fn tokens(access: &str, refresh: Option<&str>, expires_in_secs: u64) -> TokenResponse {
        TokenResponse {
            access_token: Secret::from(access.to_owned()),
            refresh_token: refresh.map(|token| Secret::from(token.to_owned())),
            expires_in: Some(Duration::from_secs(expires_in_secs)),
        }
    }

    /// Queues the result of the next `authorize` or `refresh`.
    pub fn push(&self, response: CoreResult<TokenResponse>) {
        self.state().responses.push_back(response);
    }

    /// From now on, `supports(provider)` is `false`, as in a build without
    /// that provider's OAuth client.
    pub fn without_oauth_for(&self, provider: ProviderKind) {
        self.state().unsupported.push(provider);
    }

    /// While `true`, the user has not finished signing in: `authorize`
    /// waits, and goes on once it is `false`.
    pub fn leave_unanswered(&self, unanswered: bool) {
        self.unanswered.send_replace(unanswered);
    }

    /// How many `authorize` calls wait for the user now.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.unanswered.receiver_count()
    }

    /// The refresh tokens `refresh` was called with, oldest first.
    #[must_use]
    pub fn refresh_tokens(&self) -> Vec<Secret> {
        self.state().refresh_tokens.clone()
    }

    /// How many times `authorize` was called.
    #[must_use]
    pub fn authorizations(&self) -> usize {
        self.state().authorizations
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(state: &mut State) -> CoreResult<TokenResponse> {
        state
            .responses
            .pop_front()
            .unwrap_or_else(|| Err(CoreError::Auth("no scripted response".into())))
    }
}

/// Gives other tasks one turn.
async fn yield_once() {
    let mut yielded = false;
    std::future::poll_fn(|cx| {
        if yielded {
            std::task::Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
}

#[async_trait]
impl Authenticator for FakeAuthenticator {
    async fn authorize(
        &self,
        _provider: ProviderKind,
        _login_hint: &EmailAddress,
    ) -> CoreResult<TokenResponse> {
        self.state().authorizations += 1;
        let mut unanswered = self.unanswered.subscribe();
        // The sender lives as long as `self`: this cannot fail.
        let _ = unanswered.wait_for(|unanswered| !unanswered).await;
        Self::next(&mut self.state())
    }

    fn supports(&self, provider: ProviderKind) -> bool {
        provider != ProviderKind::Generic && !self.state().unsupported.contains(&provider)
    }

    async fn refresh(
        &self,
        _provider: ProviderKind,
        refresh_token: &Secret,
    ) -> CoreResult<TokenResponse> {
        // A real refresh waits on the network: let concurrent callers run.
        yield_once().await;
        let mut state = self.state();
        state.refresh_tokens.push(refresh_token.clone());
        Self::next(&mut state)
    }
}
