//! Runs the workers and implements [`WorkerControl`] (spec §2.3).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use pulse_core::model::{AccountActivity, SendingState};
use pulse_core::ports::{MailSessions, SessionTask, WorkerControl};
use pulse_core::{AccountId, CoreError, CoreResult, OutboxJobId};
use tokio::runtime::Handle;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::SyncContext;
use crate::account_worker::AccountWorker;
use crate::activity::ActivityBoard;
use crate::backoff::Backoff;
use crate::guard::restarting;
use crate::on_demand::{self, Job};
use crate::outbox_shared::OutboxShared;
use crate::outbox_worker::OutboxWorker;
use crate::reminders;
use crate::wake_watch::woken;

/// Owns one sync task per started account, the outbox task, the reminder
/// task and the on-demand workers ([`MailSessions`], ADR 0011), and restarts a worker
/// that panicked.
///
/// Create it inside the runtime that will run the workers: every worker
/// is spawned on that runtime, even when `start_account` is called from
/// another one (the UI's). IMAP parsing
/// recurses (the nesting guard of `pulse-email` bounds it), so the runtime
/// should give its worker threads a stack of at least 8 MiB
/// (`thread_stack_size`, see M2.4); MIME parsing runs on the blocking pool
/// (`MimeCodec`), which `max_blocking_threads` bounds. Call
/// [`Self::shutdown`] before the runtime ends.
pub struct Supervisor {
    pub(crate) ctx: Arc<SyncContext>,
    /// The runtime the workers run on.
    runtime: Handle,
    activity: Arc<ActivityBoard>,
    pub(crate) outbox: Arc<OutboxShared>,
    tasks: Mutex<Tasks>,
}

#[derive(Default)]
struct Tasks {
    accounts: HashMap<AccountId, Running>,
    /// On-demand workers (ADR 0011), started by the first task of a
    /// running account and stopped with its sync worker.
    on_demand: HashMap<AccountId, (mpsc::Sender<Job>, Running)>,
    outbox: Option<Running>,
    /// Brings back chats whose reminder is due.
    reminders: Option<Running>,
    /// Syncs every account after the computer slept.
    wake_watch: Option<Running>,
    /// Set by `shutdown`: no worker starts afterwards.
    shut_down: bool,
}

struct Running {
    /// The account the task syncs; `None` for the other tasks.
    account: Option<AccountId>,
    wake: Arc<Notify>,
    cancel: CancellationToken,
    handle: JoinHandle<()>,
}

impl Supervisor {
    /// A supervisor with no account workers. The outbox worker starts at
    /// once (it first recovers jobs a crash left in `Sending`) but only
    /// works on started accounts.
    ///
    /// # Panics
    ///
    /// Outside a tokio runtime (like `tokio::spawn`).
    #[must_use]
    pub fn start(ctx: Arc<SyncContext>) -> Arc<Self> {
        let supervisor = Arc::new(Self {
            runtime: Handle::current(),
            activity: Arc::new(ActivityBoard::new(ctx.events.clone())),
            outbox: Arc::new(OutboxShared::new(ctx.events.clone())),
            tasks: Mutex::default(),
            ctx,
        });
        let cancel = CancellationToken::new();
        let settings = &supervisor.ctx.settings;
        let backoff = Backoff::new(settings.retry_first, settings.retry_max, "outbox");
        let (ctx, shared, token) = (
            supervisor.ctx.clone(),
            supervisor.outbox.clone(),
            cancel.clone(),
        );
        let handle = supervisor.runtime.spawn(restarting(
            "outbox",
            backoff,
            cancel.clone(),
            || {},
            move || OutboxWorker::new(ctx.clone(), shared.clone(), token.clone()).run(),
        ));
        supervisor.lock().outbox = Some(Running {
            account: None,
            wake: Arc::new(Notify::new()),
            cancel,
            handle,
        });
        supervisor.lock().reminders = Some(supervisor.spawn_reminders());
        supervisor.lock().wake_watch = Some(supervisor.spawn_wake_watch());
        supervisor
    }

    fn spawn_reminders(&self) -> Running {
        let cancel = CancellationToken::new();
        let settings = &self.ctx.settings;
        let backoff = Backoff::new(settings.retry_first, settings.retry_max, "reminders");
        let (ctx, token) = (self.ctx.clone(), cancel.clone());
        let handle = self.runtime.spawn(restarting(
            "reminders",
            backoff,
            cancel.clone(),
            || {},
            move || reminders::run(ctx.clone(), token.clone()),
        ));
        Running {
            account: None,
            wake: Arc::new(Notify::new()),
            cancel,
            handle,
        }
    }

    /// Spawns the task that syncs every account when the computer woke. It
    /// holds the supervisor weakly: a dropped one ends it.
    fn spawn_wake_watch(self: &Arc<Self>) -> Running {
        let cancel = CancellationToken::new();
        let (watched, clock, token) =
            (Arc::downgrade(self), self.ctx.clock.clone(), cancel.clone());
        let handle = self.runtime.spawn(async move {
            loop {
                tokio::select! {
                    () = token.cancelled() => return,
                    () = woken(clock.as_ref()) => {}
                }
                let Some(supervisor) = watched.upgrade() else {
                    return;
                };
                tracing::debug!("the computer was asleep; syncing");
                supervisor.sync_now(None);
            }
        });
        Running {
            account: None,
            wake: Arc::new(Notify::new()),
            cancel,
            handle,
        }
    }

    /// Stops every worker at once, waiting at most `stop_grace` in all for
    /// a clean end (log out, finish the current transaction) before
    /// aborting the rest. Workers cannot be started afterwards.
    pub async fn shutdown(&self) {
        let running: Vec<Running> = {
            let mut tasks = self.lock();
            tasks.shut_down = true;
            let accounts = std::mem::take(&mut tasks.accounts).into_values();
            let on_demand = std::mem::take(&mut tasks.on_demand)
                .into_values()
                .map(|(_, running)| running);
            let running: Vec<Running> = accounts
                .chain(on_demand)
                .chain(tasks.outbox.take())
                .chain(tasks.reminders.take())
                .chain(tasks.wake_watch.take())
                .collect();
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

    /// Spawns the on-demand worker of `account`. An on-demand task sets no
    /// activity, so its `Running` names no account.
    fn spawn_on_demand(&self, account: AccountId) -> (mpsc::Sender<Job>, Running) {
        let (jobs, queue) = mpsc::channel(on_demand::QUEUE);
        let cancel = CancellationToken::new();
        let handle = self.runtime.spawn(on_demand::serve(
            self.ctx.clone(),
            account,
            queue,
            cancel.clone(),
        ));
        let running = Running {
            account: None,
            wake: Arc::new(Notify::new()),
            cancel,
            handle,
        };
        (jobs, running)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Tasks> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl WorkerControl for Supervisor {
    async fn start_account(&self, account: AccountId) -> CoreResult<()> {
        self.ctx.store.account(account).await?;
        // A hidden account whose rows are going must never sync again.
        if self
            .ctx
            .store
            .accounts_being_deleted()
            .await?
            .contains(&account)
        {
            return Err(CoreError::Validation(
                "this account is being removed".into(),
            ));
        }
        let mut tasks = self.lock();
        if tasks.shut_down {
            return Err(CoreError::Validation("Pulse is shutting down".into()));
        }
        if tasks.accounts.contains_key(&account) {
            return Ok(());
        }
        let wake = Arc::new(Notify::new());
        let cancel = CancellationToken::new();
        let settings = &self.ctx.settings;
        let backoff = Backoff::new(settings.retry_first, settings.retry_max, account);
        let (ctx, activity, token, woken) = (
            self.ctx.clone(),
            self.activity.clone(),
            cancel.clone(),
            wake.clone(),
        );
        let failed = self.activity.clone();
        let handle = self.runtime.spawn(restarting(
            "sync",
            backoff,
            cancel.clone(),
            move || failed.set(account, AccountActivity::Failed),
            move || {
                AccountWorker {
                    ctx: ctx.clone(),
                    account,
                    wake: woken.clone(),
                    cancel: token.clone(),
                    activity: activity.clone(),
                }
                .run()
            },
        ));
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
        let running: Vec<Running> = {
            let mut tasks = self.lock();
            self.outbox.set_enabled(account, false);
            let on_demand = tasks.on_demand.remove(&account).map(|(_, running)| running);
            tasks
                .accounts
                .remove(&account)
                .into_iter()
                .chain(on_demand)
                .collect()
        };
        self.stop(running).await;
        // A send whose server never answers must not hang the caller (an
        // account deletion). Its job stays `Sending`, which
        // `begin_account_deletion` refuses, so nothing is lost by not
        // waiting.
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
                self.outbox.resume(*id);
            }
        }
    }

    fn wake_outbox(&self) {
        self.outbox.wake.notify_one();
    }

    async fn stop_send(&self, job: OutboxJobId) {
        self.outbox.stop_send(job).await;
    }

    fn activity(&self, account: AccountId) -> AccountActivity {
        self.activity.get(account)
    }

    fn sending(&self, account: AccountId) -> SendingState {
        self.outbox.state.get(account)
    }
}

#[async_trait]
impl MailSessions for Supervisor {
    async fn run(&self, account: AccountId, task: SessionTask) -> CoreResult<()> {
        let jobs = {
            let mut tasks = self.lock();
            if tasks.shut_down || !tasks.accounts.contains_key(&account) {
                return Err(CoreError::Validation("the account is not running".into()));
            }
            let worker = tasks
                .on_demand
                .entry(account)
                .or_insert_with(|| self.spawn_on_demand(account));
            worker.0.clone()
        };
        let (reply, answer) = oneshot::channel();
        jobs.send(Job { task, reply })
            .await
            .map_err(|_| on_demand::stopped())?;
        answer.await.map_err(|_| on_demand::stopped())?
    }
}
