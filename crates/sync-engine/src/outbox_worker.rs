//! The outbox worker (spec §5, ADR 0004): one task for every account. It
//! sends queued jobs, checks uncertain ones against Sent and finishes
//! accepted ones (`outbox_job.rs`). Never sends an `Uncertain` job.
//!
//! One job's failure never stops the others: a job's own problem moves
//! that job on (or leaves it for later); only an account that cannot be
//! reached pauses, and only that account.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use pulse_core::model::{OutboxJob, OutboxState};
use pulse_core::{AccountId, CoreError, OutboxJobId, Timestamp};
use tokio_util::sync::CancellationToken;

use crate::SyncContext;
use crate::backoff::Backoff;
use crate::context::until;
use crate::outbox_shared::OutboxShared;

/// How one job's work ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The job moved on: sent, failed, rescheduled or finished.
    Progress,
    /// Nothing changed: cancelled or retried meanwhile, or a read failed.
    /// The job is looked at again in a later pass.
    Skipped,
}

/// The account's server cannot be reached or refused the sign-in: its
/// outbox work pauses with backoff. Any other error belongs to one job.
#[derive(Debug)]
pub(crate) struct AccountDown(pub(crate) CoreError);

/// A job's step, or the account being down.
pub(crate) type JobResult = Result<Step, AccountDown>;

/// `Err(AccountDown)` for an error that means the account is unreachable
/// (`Network`, `Auth`); the error itself otherwise.
pub(crate) fn account_down(error: CoreError) -> Result<CoreError, AccountDown> {
    match error {
        CoreError::Network(_) | CoreError::Auth(_) => Err(AccountDown(error)),
        other => Ok(other),
    }
}

/// Copies to Sent that failed for a job's own reason (quota, a missing
/// folder): retried with backoff, then given up, because the mail itself
/// was delivered.
pub(crate) const SENT_COPY_ATTEMPTS: u32 = 3;

pub(crate) struct OutboxWorker {
    pub(crate) ctx: Arc<SyncContext>,
    pub(crate) shared: Arc<OutboxShared>,
    pub(crate) cancel: CancellationToken,
    /// Accounts that could not be reached, and when to try them again.
    pub(crate) paused: HashMap<AccountId, (Timestamp, Backoff)>,
    /// Failed copies to Sent: count and when to try again.
    pub(crate) copy_failures: HashMap<OutboxJobId, (u32, Timestamp)>,
    /// Job states the store refused to save (a storage error), retried
    /// each pass so a job never stays `Sending` for the session.
    pub(crate) unsaved: Vec<(OutboxJob, OutboxState)>,
}

impl OutboxWorker {
    pub(crate) fn new(
        ctx: Arc<SyncContext>,
        shared: Arc<OutboxShared>,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            ctx,
            shared,
            cancel,
            paused: HashMap::new(),
            copy_failures: HashMap::new(),
            unsaved: Vec::new(),
        }
    }

    pub(crate) async fn run(mut self) {
        self.recover().await;
        while !self.cancel.is_cancelled() {
            let delay = match self.pass().await {
                Ok(true) => Duration::ZERO,
                Ok(false) => self.next_wake().await,
                Err(error) => {
                    tracing::warn!(?error, "outbox pass failed");
                    self.ctx.settings.retry_first
                }
            };
            tokio::select! {
                () = self.cancel.cancelled() => break,
                () = self.shared.wake.notified() => {}
                () = tokio::time::sleep(delay) => {}
            }
        }
    }

    /// Jobs left in `Sending` by a crash or a kill: the result of their
    /// attempt is lost, so they become `Uncertain`, never `Queued`. A job
    /// that cannot be recovered now is logged and left for the next start;
    /// the others are still recovered.
    async fn recover(&mut self) {
        let jobs = match self.ctx.store.jobs_in_state(OutboxState::Sending).await {
            Ok(jobs) => jobs,
            Err(error) => {
                tracing::warn!(?error, "outbox recovery could not list jobs");
                return;
            }
        };
        for mut job in jobs {
            let provider = match self.ctx.store.account(job.account_id).await {
                Ok(account) => account.provider,
                Err(error) => {
                    tracing::warn!(job = ?job.id, ?error, "outbox recovery skipped a job");
                    continue;
                }
            };
            if job
                .recover_interrupted(self.ctx.clock.now(), provider)
                .is_ok()
            {
                self.save(&job, OutboxState::Sending).await;
            }
        }
    }

    /// Works on what is due once. `Ok(true)` only when the batch was full
    /// and some job moved on: then more may be due at once. Without
    /// progress the worker sleeps, so it can never spin.
    async fn pass(&mut self) -> Result<bool, CoreError> {
        self.retry_unsaved().await;
        let accounts = self.workable_accounts();
        if accounts.is_empty() {
            return Ok(false);
        }
        let now = self.ctx.clock.now();
        let mut progress = false;
        for job in self.ctx.store.jobs_in_state(OutboxState::Accepted).await? {
            let waiting = self
                .copy_failures
                .get(&job.id)
                .is_some_and(|(_, at)| *at > now);
            if accounts.contains(&job.account_id) && !waiting {
                progress |= self.attempt(job).await == Step::Progress;
            }
        }
        let limit = self.ctx.settings.outbox_batch;
        let due = self.ctx.store.due_jobs(now, limit, &accounts).await?;
        let full = due.len() >= limit as usize;
        for job in due {
            if self.cancel.is_cancelled() {
                break;
            }
            progress |= self.attempt(job).await == Step::Progress;
        }
        Ok(full && progress)
    }

    /// Works on one job, unless its account was stopped or paused meanwhile.
    async fn attempt(&mut self, job: OutboxJob) -> Step {
        let account_id = job.account_id;
        if !self.shared.is_enabled(account_id) || self.is_paused(account_id) {
            return Step::Skipped;
        }
        self.shared.busy.send_replace(Some(account_id));
        // Re-checked after marking busy: `stop_account` may have run in
        // between, and then waits for `busy` to clear.
        let result = if self.shared.is_enabled(account_id) {
            self.work(job).await
        } else {
            Ok(Step::Skipped)
        };
        self.shared.busy.send_replace(None);
        match result {
            Ok(step) => {
                if step == Step::Progress {
                    self.paused.remove(&account_id);
                }
                step
            }
            Err(AccountDown(error)) => {
                tracing::debug!(account = ?account_id, ?error, "outbox paused for account");
                self.pause(account_id);
                Step::Skipped
            }
        }
    }

    async fn work(&mut self, job: OutboxJob) -> JobResult {
        let account = match self.ctx.store.account(job.account_id).await {
            Ok(account) => account,
            Err(error) => {
                tracing::debug!(job = ?job.id, ?error, "outbox job skipped");
                return Ok(Step::Skipped);
            }
        };
        match job.state {
            OutboxState::Queued => self.send(&account, job).await,
            OutboxState::Uncertain => self.reconcile(&account, job).await,
            OutboxState::Accepted => self.finish(&account, &job).await,
            OutboxState::Sending | OutboxState::Failed => Ok(Step::Skipped),
        }
    }

    /// Saves `job` with compare-and-set. `false` if the job changed
    /// meanwhile (the user cancelled or retried it): the caller skips it.
    /// A storage error keeps the new state in memory, retried each pass.
    pub(crate) async fn save(&mut self, job: &OutboxJob, expected: OutboxState) -> bool {
        match self.ctx.store.save_job(job, expected).await {
            Ok(()) => {
                self.publish(job);
                true
            }
            Err(CoreError::Validation(_) | CoreError::NotFound(_)) => false,
            Err(error) => {
                tracing::warn!(job = ?job.id, ?error, "outbox job not saved; retrying");
                self.unsaved.push((job.clone(), expected));
                true
            }
        }
    }

    async fn retry_unsaved(&mut self) {
        for (job, expected) in std::mem::take(&mut self.unsaved) {
            self.save(&job, expected).await;
        }
    }

    pub(crate) fn publish(&self, job: &OutboxJob) {
        use pulse_core::events::CoreEvent;
        let events = &self.ctx.events;
        events.publish(CoreEvent::OutboxStatusChanged { job: job.id });
        events.publish(CoreEvent::MessagesChanged {
            conversation: job.conversation_id,
        });
    }

    /// Started accounts whose pause (if any) has ended.
    fn workable_accounts(&self) -> Vec<AccountId> {
        let mut accounts = self.shared.enabled();
        accounts.retain(|account| !self.is_paused(*account));
        accounts
    }

    fn is_paused(&self, account: AccountId) -> bool {
        self.paused
            .get(&account)
            .is_some_and(|(until, _)| self.ctx.clock.now() < *until)
    }

    fn pause(&mut self, account: AccountId) {
        let settings = &self.ctx.settings;
        let now = self.ctx.clock.now();
        let (until, backoff) = self.paused.entry(account).or_insert_with(|| {
            (
                now,
                Backoff::new(settings.retry_first, settings.retry_max, account),
            )
        });
        *until = now.plus(backoff.next_delay());
    }

    /// How long to sleep: until the next scheduled job of a workable
    /// account, the end of a pause, a Sent-copy retry or a save retry; at
    /// most `retry_max`. Only times in the future count: a time already
    /// past belongs to a job that was skipped, and must not make the
    /// worker spin. `start_account` and `wake_outbox` wake it early.
    async fn next_wake(&self) -> Duration {
        let clock = self.ctx.clock.as_ref();
        let now = clock.now();
        let mut times: Vec<Timestamp> = Vec::new();
        if let Ok(Some(at)) = self
            .ctx
            .store
            .next_attempt_at(&self.workable_accounts())
            .await
        {
            times.push(at);
        }
        let enabled = self.shared.enabled();
        times.extend(
            self.paused
                .iter()
                .filter(|(account, _)| enabled.contains(account))
                .map(|(_, (at, _))| *at),
        );
        times.extend(self.copy_failures.values().map(|(_, at)| *at));
        let mut delay = self.ctx.settings.retry_max;
        if !self.unsaved.is_empty() {
            delay = delay.min(self.ctx.settings.retry_first);
        }
        for at in times.into_iter().filter(|at| *at > now) {
            delay = delay.min(until(clock, at));
        }
        delay
    }
}
