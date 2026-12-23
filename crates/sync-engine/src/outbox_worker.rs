//! The outbox worker (spec §5, ADR 0004): one task for every account. It
//! sends queued jobs, checks uncertain ones against Sent and finishes
//! accepted ones (`outbox_job.rs`). Never sends an `Uncertain` job.
//!
//! One job's failure never stops the others: a job's own problem moves
//! that job on (or leaves it for later); only an account that cannot be
//! reached pauses, and only that account. Each account gets its own batch
//! per pass, so an account with many jobs it cannot send never holds up
//! another account's job, and a job that cannot be read is moved later
//! instead of staying at the head of its account's queue.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use pulse_core::model::{OutboxJob, OutboxState, SendingState};
use pulse_core::{AccountId, CoreError, OutboxJobId, Timestamp};
use tokio_util::sync::CancellationToken;

use crate::SyncContext;
use crate::backoff::Backoff;
use crate::context::until;
use crate::notify;
use crate::outbox_shared::OutboxShared;

/// How one job's work ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The job moved on: sent, failed, rescheduled or finished.
    Progress,
    /// Nothing changed: cancelled or retried meanwhile. The job is looked
    /// at again in a later pass.
    Skipped,
    /// The job could not be looked at: reading its account or message
    /// failed. It is postponed with backoff (no attempt counted), so a
    /// row that stays unreadable does not hold up the jobs behind it.
    Stuck,
}

/// Whether the user hears that a job now is `Failed` or `Uncertain`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Report {
    /// By a notice.
    Notice,
    /// Not at all: it is the user's own doing.
    Quiet,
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
    pub(crate) unsaved: Vec<(OutboxJob, OutboxState, Report)>,
    /// How often each stuck job was postponed in a row, for its backoff.
    pub(crate) stuck: HashMap<OutboxJobId, u32>,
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
            stuck: HashMap::new(),
        }
    }

    pub(crate) async fn run(mut self) {
        self.recover().await;
        while !self.cancel.is_cancelled() {
            let started = self.ctx.clock.now();
            let delay = match self.pass(started).await {
                Ok(true) => Duration::ZERO,
                Ok(false) => self.next_wake(started).await,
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

    /// Works on what is due at `now` once, one batch per account.
    /// `Ok(true)` only when an account's batch was full and some job of it
    /// moved on: then more may be due at once. Without progress the worker
    /// sleeps, so it can never spin.
    async fn pass(&mut self, now: Timestamp) -> Result<bool, CoreError> {
        for account in self.shared.take_resumed() {
            self.paused.remove(&account);
        }
        self.retry_unsaved().await;
        self.forget_removed_jobs().await;
        let accepted = self.ctx.store.jobs_in_state(OutboxState::Accepted).await?;
        self.forget_settled_accounts(&accepted).await;
        let accounts = self.workable_accounts();
        if accounts.is_empty() {
            return Ok(false);
        }
        // A job gone with its account keeps no copy schedule (and no wake).
        self.copy_failures
            .retain(|id, _| accepted.iter().any(|job| job.id == *id));
        for job in accepted {
            let waiting = self
                .copy_failures
                .get(&job.id)
                .is_some_and(|(_, at)| *at > now);
            if accounts.contains(&job.account_id) && !waiting {
                self.attempt(job).await;
            }
        }
        let limit = self.ctx.settings.outbox_batch;
        let mut more = false;
        for account in accounts {
            // Paused by its own Sent copy above: its batch can wait.
            if self.cancel.is_cancelled() || self.is_paused(account) {
                continue;
            }
            let due = self.ctx.store.due_jobs(now, limit, &[account]).await?;
            let full = due.len() >= limit as usize;
            let mut progress = false;
            for job in due {
                if self.cancel.is_cancelled() {
                    break;
                }
                progress |= self.attempt(job).await == Step::Progress;
            }
            more |= full && progress;
        }
        Ok(more)
    }

    /// Works on one job, unless its account was stopped or paused meanwhile.
    async fn attempt(&mut self, job: OutboxJob) -> Step {
        let account_id = job.account_id;
        if !self.shared.is_enabled(account_id) || self.is_paused(account_id) {
            return Step::Skipped;
        }
        let busy = self.shared.mark_busy(account_id);
        // Re-checked after marking busy: `stop_account` may have run in
        // between, and then waits for `busy` to clear.
        let result = if self.shared.is_enabled(account_id) {
            self.work(job.clone()).await
        } else {
            Ok(Step::Skipped)
        };
        drop(busy);
        match result {
            Ok(Step::Stuck) => {
                self.postpone(job).await;
                Step::Stuck
            }
            Ok(step) => {
                if step == Step::Progress {
                    self.paused.remove(&account_id);
                    self.shared.state.set(account_id, SendingState::Ready);
                    self.stuck.remove(&job.id);
                }
                step
            }
            Err(AccountDown(error)) => {
                tracing::debug!(account = ?account_id, ?error, "outbox paused for account");
                self.pause(account_id, &error);
                Step::Skipped
            }
        }
    }

    async fn work(&mut self, job: OutboxJob) -> JobResult {
        let account = match self.ctx.store.account(job.account_id).await {
            Ok(account) => account,
            Err(error) => {
                tracing::debug!(job = ?job.id, ?error, "outbox job's account unreadable");
                return Ok(Step::Stuck);
            }
        };
        match job.state {
            OutboxState::Queued => self.send(&account, job).await,
            OutboxState::Uncertain => self.reconcile(&account, job).await,
            OutboxState::Accepted => self.finish(&account, &job).await,
            OutboxState::Sending | OutboxState::Failed => Ok(Step::Skipped),
        }
    }

    /// [`Self::store`] with a notice.
    pub(crate) async fn save(&mut self, job: &OutboxJob, expected: OutboxState) -> bool {
        self.store(job, expected, Report::Notice).await
    }

    /// Saves `job` with compare-and-set. `false` if the job changed
    /// meanwhile (the user cancelled or retried it): the caller skips it.
    /// A storage error keeps the new state in memory, retried each pass.
    /// Once stored, a changed state is told as `report` says.
    pub(crate) async fn store(
        &mut self,
        job: &OutboxJob,
        expected: OutboxState,
        report: Report,
    ) -> bool {
        match self.ctx.store.save_job(job, expected).await {
            Ok(()) => {
                self.publish(job);
                if report == Report::Notice && job.state != expected {
                    notify::send_problem(&self.ctx, job).await;
                }
                true
            }
            Err(CoreError::Validation(_) | CoreError::NotFound(_)) => false,
            Err(error) => {
                tracing::warn!(job = ?job.id, ?error, "outbox job not saved; retrying");
                self.unsaved.push((job.clone(), expected, report));
                true
            }
        }
    }

    async fn retry_unsaved(&mut self) {
        for (job, expected, report) in std::mem::take(&mut self.unsaved) {
            self.store(&job, expected, report).await;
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

    /// Moves a stuck job later with backoff, without counting an attempt.
    async fn postpone(&mut self, mut job: OutboxJob) {
        let settings = &self.ctx.settings;
        let times = self.stuck.entry(job.id).or_insert(0);
        *times += 1;
        let mut backoff = Backoff::new(settings.retry_first, settings.retry_max, job.id);
        for _ in 1..*times {
            backoff.next_delay();
        }
        let expected = job.state;
        if job
            .postpone(self.ctx.clock.now().plus(backoff.next_delay()))
            .is_ok()
        {
            tracing::debug!(job = ?job.id, "outbox job postponed");
            self.save(&job, expected).await;
        }
    }

    /// Drops what the worker remembers about jobs that are gone (sent,
    /// cancelled, or deleted with their account).
    async fn forget_removed_jobs(&mut self) {
        let remembered: Vec<OutboxJobId> = self.stuck.keys().copied().collect();
        for id in remembered {
            if matches!(
                self.ctx.store.outbox_job(id).await,
                Err(CoreError::NotFound(_))
            ) {
                self.stuck.remove(&id);
            }
        }
    }

    /// An account with nothing left to send has nothing that waits: the
    /// user hears no more of a server that refused it.
    async fn forget_settled_accounts(&self, accepted: &[OutboxJob]) {
        for account in self.shared.state.not_default() {
            let waits = accepted.iter().any(|job| job.account_id == account)
                || !matches!(self.ctx.store.next_attempt_at(&[account]).await, Ok(None));
            if !waits {
                self.shared.state.set(account, SendingState::Ready);
            }
        }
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

    /// Pauses the account's outbox: with backoff while its server cannot
    /// be reached, for `retry_max` when it refused the sign-in, as the
    /// sync worker does: retrying refused credentials every few seconds
    /// can get the account locked by its provider. The account list shows
    /// why.
    fn pause(&mut self, account: AccountId, error: &CoreError) {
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

    /// How long to sleep after the pass that started at `pass_start`:
    /// until the next scheduled job of a workable account, the end of a
    /// pause, a Sent-copy retry or a save retry; at most `retry_max`. A
    /// time after `pass_start` counts even if it has passed since (the job
    /// became due during the pass: no wait). A time at or before it was
    /// seen by the pass, which left the job alone (paused, stopped or
    /// changed meanwhile): it must not make the worker spin.
    /// `start_account` and `wake_outbox` wake it early.
    async fn next_wake(&self, pass_start: Timestamp) -> Duration {
        let clock = self.ctx.clock.as_ref();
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
        for at in times.into_iter().filter(|at| *at > pass_start) {
            delay = delay.min(until(clock, at));
        }
        delay
    }
}
