//! Runs the workers and implements [`WorkerControl`] (spec §2.3).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use pulse_core::model::AccountActivity;
use pulse_core::ports::WorkerControl;
use pulse_core::{AccountId, CoreError, CoreResult};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::SyncContext;
use crate::account_worker::AccountWorker;
use crate::activity::ActivityBoard;
use crate::outbox_shared::OutboxShared;
use crate::outbox_worker::OutboxWorker;

/// Owns one sync task per started account and the outbox task.
///
/// Create it inside the runtime that will run the workers. IMAP parsing
/// recurses (the nesting guard of `pulse-email` bounds it), so the runtime
/// should give its worker threads a stack of at least 8 MiB
/// (`thread_stack_size`, see M2.4); MIME parsing runs on the blocking pool
/// (`MimeCodec`), which `max_blocking_threads` bounds. Call
/// [`Self::shutdown`] before the runtime ends.
pub struct Supervisor {
    ctx: Arc<SyncContext>,
    activity: Arc<ActivityBoard>,
    outbox: Arc<OutboxShared>,
    tasks: Mutex<Tasks>,
}

#[derive(Default)]
struct Tasks {
    accounts: HashMap<AccountId, Running>,
    outbox: Option<Running>,
    /// Set by `shutdown`: no worker starts afterwards.
    shut_down: bool,
}

struct Running {
    /// The account the task syncs; `None` for the outbox task.
    account: Option<AccountId>,
    wake: Arc<Notify>,
    cancel: CancellationToken,
    handle: JoinHandle<()>,
}

impl Supervisor {
    /// A supervisor with no account workers. The outbox worker starts at
    /// once (it first recovers jobs a crash left in `Sending`) but only
    /// works on started accounts.
    #[must_use]
    pub fn start(ctx: Arc<SyncContext>) -> Arc<Self> {
        let supervisor = Arc::new(Self {
            activity: Arc::new(ActivityBoard::new(ctx.events.clone())),
            outbox: Arc::new(OutboxShared::new()),
            tasks: Mutex::default(),
            ctx,
        });
        let cancel = CancellationToken::new();
        let worker = OutboxWorker::new(
            supervisor.ctx.clone(),
            supervisor.outbox.clone(),
            cancel.clone(),
        );
        let handle = tokio::spawn(worker.run());
        supervisor.lock().outbox = Some(Running {
            account: None,
            wake: Arc::new(Notify::new()),
            cancel,
            handle,
        });
        supervisor
    }

    /// Stops every worker at once, waiting at most `stop_grace` in all for
    /// a clean end (log out, finish the current transaction) before
    /// aborting the rest. Workers cannot be started afterwards.
    pub async fn shutdown(&self) {
        let running: Vec<Running> = {
            let mut tasks = self.lock();
            tasks.shut_down = true;
            let accounts = std::mem::take(&mut tasks.accounts).into_values();
            let running: Vec<Running> = accounts.chain(tasks.outbox.take()).collect();
            for account in running.iter().filter_map(|r| r.account) {
                self.outbox.set_enabled(account, false);
            }
            running
        };
        self.stop(running).await;
    }

    /// Cancels every task of `running` at once and waits for them until
    /// one `stop_grace` has passed, then aborts the rest. An aborted
    /// account worker could not record `Stopped` itself.
    async fn stop(&self, running: Vec<Running>) {
        for task in &running {
            task.cancel.cancel();
            task.wake.notify_one();
        }
        self.outbox.wake.notify_one();
        let deadline = tokio::time::Instant::now() + self.ctx.settings.stop_grace;
        for task in running {
            let mut handle = task.handle;
            if tokio::time::timeout_at(deadline, &mut handle)
                .await
                .is_err()
            {
                handle.abort();
                let _ = handle.await;
                if let Some(account) = task.account {
                    self.activity.set(account, AccountActivity::Stopped);
                }
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Tasks> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl WorkerControl for Supervisor {
    async fn start_account(&self, account: AccountId) -> CoreResult<()> {
        self.ctx.store.account(account).await?;
        let mut tasks = self.lock();
        if tasks.shut_down {
            return Err(CoreError::Validation("Pulse is shutting down".into()));
        }
        if tasks.accounts.contains_key(&account) {
            return Ok(());
        }
        let wake = Arc::new(Notify::new());
        let cancel = CancellationToken::new();
        let worker = AccountWorker {
            ctx: self.ctx.clone(),
            account,
            wake: wake.clone(),
            cancel: cancel.clone(),
            activity: self.activity.clone(),
        };
        let handle = tokio::spawn(worker.run());
        tasks.accounts.insert(
            account,
            Running {
                account: Some(account),
                wake,
                cancel,
                handle,
            },
        );
        // Under the lock, like the disabling in `stop_account`: whatever
        // the order of the two calls, the outbox works on an account
        // exactly while its worker runs.
        self.outbox.set_enabled(account, true);
        drop(tasks);
        self.outbox.wake.notify_one();
        Ok(())
    }

    async fn stop_account(&self, account: AccountId) -> CoreResult<()> {
        let running = {
            let mut tasks = self.lock();
            self.outbox.set_enabled(account, false);
            tasks.accounts.remove(&account)
        };
        if let Some(running) = running {
            self.stop(vec![running]).await;
        }
        // A send whose server never answers must not hang the caller (an
        // account deletion). Its job stays `Sending`, which
        // `delete_account` refuses, so nothing is lost by not waiting.
        let grace = self.ctx.settings.stop_grace;
        if tokio::time::timeout(grace, self.outbox.idle_for(account))
            .await
            .is_err()
        {
            tracing::warn!(?account, "an outbox attempt is still running");
        }
        Ok(())
    }

    fn sync_now(&self, account: Option<AccountId>) {
        let tasks = self.lock();
        for (id, running) in &tasks.accounts {
            if account.is_none_or(|wanted| wanted == *id) {
                running.wake.notify_one();
            }
        }
    }

    fn wake_outbox(&self) {
        self.outbox.wake.notify_one();
    }

    fn activity(&self, account: AccountId) -> AccountActivity {
        self.activity.get(account)
    }
}
