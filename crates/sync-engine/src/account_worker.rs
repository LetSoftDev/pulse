//! The sync worker of one account (spec §4): connect, discover folders,
//! sync, wait in IDLE, and reconnect with backoff after errors.

use std::sync::Arc;
use std::time::Duration;

use pulse_core::Timestamp;
use pulse_core::events::CoreEvent;
use pulse_core::model::{AccountActivity, IdleOutcome, UNAVAILABLE_RETRY_FIRST};
use pulse_core::rules::{SyncPlan, sync_plan, with_fallback_roles};
use pulse_core::services::IngestService;
use pulse_core::{AccountId, CoreError, CoreResult};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::activity::ActivityBoard;
use crate::backoff::Backoff;
use crate::connection::Connection;
use crate::folder_sync::{FolderMemory, sync_folder};
use crate::read_marks::push_read_marks;
use crate::{SyncContext, SyncSettings};

/// Runs until `cancel` fires. Errors never end the worker: they set the
/// account's activity and the worker retries after a delay (or at once
/// on `wake`).
pub(crate) struct AccountWorker {
    pub(crate) ctx: Arc<SyncContext>,
    pub(crate) account: AccountId,
    pub(crate) wake: Arc<Notify>,
    pub(crate) cancel: CancellationToken,
    pub(crate) activity: Arc<ActivityBoard>,
}

impl AccountWorker {
    pub(crate) async fn run(self) {
        let settings = &self.ctx.settings;
        let mut backoff = Backoff::new(settings.retry_first, settings.retry_max, self.account);
        let ingest = IngestService::new(
            self.ctx.store.clone(),
            self.ctx.clock.clone(),
            self.ctx.events.clone(),
        );
        while !self.cancel.is_cancelled() {
            let error = self.connected(&ingest, &mut backoff).await;
            if self.cancel.is_cancelled() {
                break;
            }
            let (activity, delay) = paused(&error, &mut backoff, settings);
            tracing::debug!(account = ?self.account, ?activity, ?delay, "sync paused");
            self.activity.set(self.account, activity);
            tokio::select! {
                () = self.cancel.cancelled() => break,
                // The user or a wake-up asked: what failed before says little
                // about now, and the network may need a few seconds.
                () = self.wake.notified() => backoff.reset(),
                () = tokio::time::sleep(delay) => {}
            }
        }
        self.activity.set(self.account, AccountActivity::Stopped);
    }

    /// One connection's life: returns the error that ended it, or
    /// `Network` after a clean stop (ignored: the caller sees `cancel`).
    async fn connected(&self, ingest: &IngestService, backoff: &mut Backoff) -> CoreError {
        let account = match self.ctx.store.account(self.account).await {
            Ok(account) => account,
            Err(error) => return error,
        };
        let mut conn = Connection::new(self.ctx.clone(), account);
        self.activity.set(self.account, AccountActivity::Connecting);
        // A folder of the plan that vanished (`NotFound` twice in a row)
        // is dropped by listing the folders again, once per connection.
        let mut rediscovered = false;
        let error = loop {
            let error = match self.plan(&mut conn).await {
                Ok(plan) => self.sync_loop(&mut conn, ingest, &plan, backoff).await,
                Err(error) => error,
            };
            if matches!(error, CoreError::NotFound(_)) && !rediscovered {
                rediscovered = true;
                continue;
            }
            break error;
        };
        conn.close().await;
        error
    }

    async fn plan(&self, conn: &mut Connection) -> CoreResult<SyncPlan> {
        let result = conn.session().await?.list_folders().await;
        let folders = with_fallback_roles(conn.after(result)?);
        self.ctx.store.save_folders(self.account, &folders).await?;
        sync_plan(conn.account().provider, &folders)
            .ok_or_else(|| CoreError::Protocol("the server lists no INBOX".into()))
    }

    async fn sync_loop(
        &self,
        conn: &mut Connection,
        ingest: &IngestService,
        plan: &SyncPlan,
        backoff: &mut Backoff,
    ) -> CoreError {
        let mut memory: Vec<FolderMemory> = plan
            .folders
            .iter()
            .map(|_| FolderMemory::default())
            .collect();
        loop {
            self.activity.set(self.account, AccountActivity::Syncing);
            let pass_started = self.ctx.clock.now();
            if let Err(error) = push_read_marks(conn, &self.ctx, self.account).await {
                return error;
            }
            let mut backfill_pending = false;
            let mut synced = None;
            for (folder, memory) in plan.folders.iter().zip(memory.iter_mut()) {
                if self.cancel.is_cancelled() {
                    return stopped();
                }
                match sync_folder(conn, &self.ctx, ingest, folder, memory).await {
                    Ok(outcome) => {
                        backfill_pending |= outcome.backfill_pending;
                        if *folder == plan.watch {
                            synced = Some(outcome.synced);
                        }
                    }
                    Err(error) => return error,
                }
            }
            backoff.reset();
            self.ctx.events.publish(CoreEvent::SyncProgress {
                account: self.account,
            });
            if backfill_pending {
                continue;
            }
            if self.cancel.is_cancelled() {
                return stopped();
            }
            self.activity.set(self.account, AccountActivity::Idle);
            let Some(synced) = synced else {
                return CoreError::Protocol("the watched folder was not synced".into());
            };
            let wait = match self.idle_wait(plan, &memory, pass_started).await {
                Ok(wait) => wait,
                Err(error) => return error,
            };
            let idle = match conn.session().await {
                Ok(session) => session.idle(&plan.watch, synced, wait, &self.wake).await,
                Err(error) => return error,
            };
            match conn.after(idle) {
                Ok(IdleOutcome::Changed | IdleOutcome::TimedOut | IdleOutcome::Woken) => {}
                Err(error) => return error,
            }
        }
    }
}

impl AccountWorker {
    /// How long to wait in IDLE: until the next unreadable record of a
    /// synced folder is due, or its flags are to be read again (without
    /// CONDSTORE), at most `idle_wait`. Records due before the
    /// pass began were retried by it (or are past `RETRIES_PER_PASS`, and
    /// wait one `idle_wait` per ten, as before), so they do not count; a
    /// record that fell due during the pass waits at least
    /// [`UNAVAILABLE_RETRY_FIRST`], so the worker never spins.
    async fn idle_wait(
        &self,
        plan: &SyncPlan,
        memory: &[FolderMemory],
        pass_started: Timestamp,
    ) -> CoreResult<Duration> {
        let mut wait = self.ctx.settings.idle_wait;
        let now = self.ctx.clock.now();
        for (folder, memory) in plan.folders.iter().zip(memory) {
            let next = self
                .ctx
                .store
                .next_unreadable_retry(self.account, folder, pass_started)
                .await?;
            let flags = memory.flags_due(self.ctx.settings.flag_refresh);
            for next in next.into_iter().chain(flags) {
                wait = wait.min(next.duration_since(now).max(UNAVAILABLE_RETRY_FIRST));
            }
        }
        Ok(wait)
    }
}

fn stopped() -> CoreError {
    CoreError::Network("stopped".into())
}

/// What the account shows after `error`, and how long until it retries.
fn paused(
    error: &CoreError,
    backoff: &mut Backoff,
    settings: &SyncSettings,
) -> (AccountActivity, Duration) {
    match error {
        CoreError::Network(_) => (AccountActivity::Offline, backoff.next_delay()),
        // A busy or locked database usually clears in seconds: retry as
        // soon as a network failure would.
        CoreError::Storage(_) => (AccountActivity::Failed, backoff.next_delay()),
        CoreError::Auth(_) => (AccountActivity::NeedsSignIn, settings.retry_max),
        _ => (AccountActivity::Failed, settings.retry_max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_errors_back_off_like_network_errors() {
        let settings = SyncSettings::default();
        let mut backoff = Backoff::new(settings.retry_first, settings.retry_max, 1);
        let (activity, delay) = paused(&CoreError::Storage("busy".into()), &mut backoff, &settings);
        assert_eq!(activity, AccountActivity::Failed);
        assert!(delay <= settings.retry_first, "{delay:?}");
        let (_, delay) = paused(
            &CoreError::Protocol("no INBOX".into()),
            &mut backoff,
            &settings,
        );
        assert_eq!(delay, settings.retry_max);
    }
}
