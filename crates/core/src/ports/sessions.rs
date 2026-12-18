//! IMAP work the user asks for, run outside the sync loop (ADR 0011).

use std::future::Future;
use std::pin::Pin;

use async_trait::async_trait;

use crate::ports::MailSession;
use crate::{AccountId, CoreError, CoreResult};

/// The future of a [`SessionTask`]; it borrows the session.
pub type SessionFuture<'s> = Pin<Box<dyn Future<Output = CoreResult<()>> + Send + 's>>;

/// Work for an on-demand session: an async closure over the session. A
/// trait object cannot take a generic closure, hence the box; use
/// [`on_session`] rather than building one by hand.
pub type SessionTask = Box<dyn for<'s> FnOnce(&'s mut dyn MailSession) -> SessionFuture<'s> + Send>;

/// IMAP work the user asked for (a download, "Save original", a move to
/// Trash), run on a session of its own outside the sync loop (ADR 0011).
/// The logic stays in core services, written against `&mut dyn
/// MailSession`; the implementation only owns the connection. Implemented
/// by the `pulse-sync` supervisor; `testing::DirectSessions` connects per
/// task.
#[async_trait]
pub trait MailSessions: Send + Sync {
    /// Runs `task` on an IMAP session of `account` and waits for it. Tasks
    /// of one account run one at a time. Errors: the task's own; those of
    /// connecting (`Auth`, `Network`, `Protocol`, as for
    /// [`MailTransport::connect`](crate::ports::MailTransport::connect));
    /// `Validation` if the account is not running (stopped, being deleted,
    /// Pulse shutting down); `Network` if the task timed out or the
    /// account was stopped while it waited or ran.
    async fn run(&self, account: AccountId, task: SessionTask) -> CoreResult<()>;
}

/// Runs `work` on an on-demand session of `account` and returns what it
/// returns. The closure's signature is inferred from this bound:
///
/// ```ignore
/// let raw = on_session(sessions, account, move |session| {
///     Box::pin(async move { fetch_whole(session, &locations).await })
/// })
/// .await?;
/// ```
///
/// # Errors
///
/// Those of [`MailSessions::run`].
pub async fn on_session<T, F>(
    sessions: &dyn MailSessions,
    account: AccountId,
    work: F,
) -> CoreResult<T>
where
    T: Send + 'static,
    F: for<'s> FnOnce(
            &'s mut dyn MailSession,
        ) -> Pin<Box<dyn Future<Output = CoreResult<T>> + Send + 's>>
        + Send
        + 'static,
{
    let (sender, mut receiver) = tokio::sync::oneshot::channel();
    sessions
        .run(
            account,
            Box::new(move |session| {
                Box::pin(async move {
                    let value = work(session).await?;
                    // The receiver is still here: `run` has not returned.
                    let _ = sender.send(value);
                    Ok(())
                })
            }),
        )
        .await?;
    // An implementation that answered `Ok` without running the task.
    receiver
        .try_recv()
        .map_err(|_| CoreError::Network("the task ended without a result".into()))
}
