//! Which accounts the outbox leaves alone for a while, and what the account
//! list says about it: their server cannot be reached or refused the
//! sign-in.

use pulse_core::model::{OutboxJob, OutboxState, SendingState};
use pulse_core::{AccountId, CoreError, CoreResult};

use crate::backoff::Backoff;
use crate::outbox_worker::OutboxWorker;

impl OutboxWorker {
    /// An account with nothing left to send has nothing that waits: the
    /// user hears no more of a server that refused it.
    pub(crate) async fn forget_settled_accounts(&self, accepted: &[OutboxJob]) {
        let troubled = self.shared.state.not_default();
        if troubled.is_empty() {
            return;
        }
        let Ok(open) = self.open_jobs().await else {
            return;
        };
        for account in troubled {
            let mut jobs = accepted.iter().chain(&open);
            if !jobs.any(|job| job.account_id == account) {
                self.shared.state.set(account, SendingState::Ready);
            }
        }
    }

    /// The jobs the worker still has something to do for. One that waits for
    /// the time the user chose is not held up by its account.
    async fn open_jobs(&self) -> CoreResult<Vec<OutboxJob>> {
        let (store, now) = (&self.ctx.store, self.ctx.clock.now());
        let mut open = store.jobs_in_state(OutboxState::Queued).await?;
        open.extend(store.jobs_in_state(OutboxState::Uncertain).await?);
        open.retain(|job| job.next_attempt_at.is_some() && job.waits_until(now).is_none());
        Ok(open)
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
