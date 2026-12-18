//! The on-demand worker of one account (ADR 0011): runs the tasks of
//! `MailSessions::run` one at a time on a connection of its own, which
//! the sync worker's IDLE never shares.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures_util::FutureExt;
use pulse_core::ports::SessionTask;
use pulse_core::{AccountId, CoreError, CoreResult};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::SyncContext;
use crate::connection::Connection;

/// How many tasks may wait for an account's on-demand worker; a caller
/// past that waits to enqueue.
pub(crate) const QUEUE: usize = 16;

/// One task and where its result goes.
pub(crate) struct Job {
    pub(crate) task: SessionTask,
    pub(crate) reply: oneshot::Sender<CoreResult<()>>,
}

/// The error of a task that never ran or was cut off by `stop_account`
/// or `shutdown`.
pub(crate) fn stopped() -> CoreError {
    CoreError::Network("the account was stopped".into())
}

/// Serves `jobs` until `cancel`. The connection opens with the first
/// task and closes after `on_demand_linger` without work. Each task runs
/// under `on_demand_timeout`; a task that times out or panics drops the
/// connection (it may be mid-command) and the next task opens a new one.
/// A task whose caller has gone is skipped. On `cancel` a running task is
/// dropped and its caller, like every queued one, gets [`stopped`].
pub(crate) async fn serve(
    ctx: Arc<SyncContext>,
    account: AccountId,
    mut jobs: mpsc::Receiver<Job>,
    cancel: CancellationToken,
) {
    let mut conn: Option<Connection> = None;
    loop {
        let open = conn.as_ref().is_some_and(Connection::is_open);
        let job = tokio::select! {
            () = cancel.cancelled() => break,
            job = jobs.recv() => match job {
                Some(job) => job,
                None => break,
            },
            () = tokio::time::sleep(ctx.settings.on_demand_linger), if open => {
                if let Some(mut idle) = conn.take() {
                    idle.close().await;
                }
                continue;
            }
        };
        if job.reply.is_closed() {
            continue;
        }
        let limit = ctx.settings.on_demand_timeout;
        let attempt = AssertUnwindSafe(run(&ctx, account, &mut conn, job.task)).catch_unwind();
        let result = tokio::select! {
            () = cancel.cancelled() => {
                let _ = job.reply.send(Err(stopped()));
                // Mid-command: dropped, not logged out.
                conn = None;
                break;
            }
            ended = tokio::time::timeout(limit, attempt) => match ended {
                Ok(Ok(result)) => result,
                Ok(Err(_panic)) => {
                    tracing::error!(?account, "an on-demand task panicked");
                    conn = None;
                    Err(CoreError::Protocol("the task failed unexpectedly".into()))
                }
                Err(_elapsed) => {
                    tracing::warn!(?account, "an on-demand task took too long");
                    conn = None;
                    Err(CoreError::Network("the server took too long".into()))
                }
            }
        };
        let _ = job.reply.send(result);
    }
    if let Some(mut idle) = conn.take() {
        idle.close().await;
    }
}

/// Runs `task` on the account's connection, opening it if needed (the
/// sync engine's rules: stored credentials, one OAuth refresh on `Auth`,
/// dropped after an error that ended it).
async fn run(
    ctx: &Arc<SyncContext>,
    account: AccountId,
    conn: &mut Option<Connection>,
    task: SessionTask,
) -> CoreResult<()> {
    let conn = match conn {
        Some(conn) => conn,
        None => {
            let stored = ctx.store.account(account).await?;
            conn.insert(Connection::new(ctx.clone(), stored))
        }
    };
    let session = conn.session().await?;
    let result = task(session).await;
    conn.after(result)
}
