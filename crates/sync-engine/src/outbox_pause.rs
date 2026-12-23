//! Which accounts the outbox leaves alone for a while, and what the account
//! list says about it: their server cannot be reached or refused the
//! sign-in.

use pulse_core::model::{OutboxJob, SendingState};
use pulse_core::{AccountId, CoreError};

use crate::backoff::Backoff;
use crate::outbox_worker::OutboxWorker;

impl OutboxWorker {
    /// An account with nothing left to send has nothing that waits: the
    /// user hears no more of a server that refused it.
    pub(crate) async fn forget_settled_accounts(&self, accepted: &[OutboxJob]) {
        for account in self.shared.state.not_default() {
            let waits = accepted.iter().any(|job| job.account_id == account)
                || !matches!(self.ctx.store.next_attempt_at(&[account]).await, Ok(None));
            if !waits {
                self.shared.state.set(account, SendingState::Ready);
            }
        }
    }

    /// Started accounts whose pause (if any) has ended.
    pub(crate) fn workable_accounts(&self) -> Vec<AccountId> {
        let mut accounts = self.shared.enabled();
        accounts.retain(|account| !self.is_paused(*account));
        accounts
    }

    pub(crate) fn is_paused(&self, account: AccountId) -> bool {
        self.paused
            .get(&account)
            .is_some_and(|(until, _)| self.ctx.clock.now() < *until)
    }

    /// Pauses the account's outbox: with backoff while its server cannot
    /// be reached, for `retry_max` when it refused the sign-in, as the
    /// sync worker does: retrying refused credentials every few seconds
    /// can get the account locked by its provider. The account list shows
    /// why.
    pub(crate) fn pause(&mut self, account: AccountId, error: &CoreError) {
        let settings = &self.ctx.settings;
        let now = self.ctx.clock.now();
        let (until, backoff) = self.paused.entry(account).or_insert_with(|| {
            (
                now,
                Backoff::new(settings.retry_first, settings.retry_max, account),
            )
        });
        let delay = match error {
            CoreError::Auth(_) => settings.retry_max,
            _ => backoff.next_delay(),
        };
        *until = now.plus(delay);
        let state = match error {
            CoreError::Auth(_) => SendingState::NeedsSignIn,
            CoreError::Network(_) => SendingState::Offline,
            _ => SendingState::Failed,
        };
        self.shared.state.set(account, state);
    }
}
