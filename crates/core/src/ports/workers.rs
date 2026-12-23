//! Background work, as the core sees it (spec §2.2, §2.3).

use async_trait::async_trait;

use crate::model::{AccountActivity, SendingState};
use crate::{AccountId, CoreResult, OutboxJobId};

/// The core's handle to the background workers: implemented by the
/// `pulse-sync` supervisor and wired by the runtime, so facade commands
/// reach the workers without `pulse-core` depending on `pulse-sync`.
///
/// `sync_now` and `wake_outbox` only nudge: they return at once, never
/// fail, and a nudge for work that is not running is ignored.
#[async_trait]
pub trait WorkerControl: Send + Sync {
    /// Starts syncing the stored account (after it was added, or at
    /// startup). Starting a running account does nothing. `NotFound` if
    /// the account is not stored; `Validation` if it is being deleted.
    async fn start_account(&self, account: AccountId) -> CoreResult<()>;
    /// Stops the account's sync and waits until its worker has ended, and
    /// until no outbox attempt of the account is running, each for a
    /// bounded time (the worker is aborted; an attempt whose server does
    /// not answer keeps its job `Sending`, which
    /// `begin_account_deletion` refuses). Call it before deleting the
    /// account. Stopping a stopped account does nothing.
    async fn stop_account(&self, account: AccountId) -> CoreResult<()>;
    /// Asks for a sync now: one account, or every running one. An outbox
    /// that waits because the server refused or did not answer tries again
    /// too.
    fn sync_now(&self, account: Option<AccountId>);
    /// Tells the outbox worker to look at the queue now.
    fn wake_outbox(&self);
    /// Stops the attempt that is sending `job`, unless the server may
    /// already have the message, and returns once its result is stored
    /// (`Failed`, or whatever the attempt came to first). Does nothing if
    /// the job is not being sent.
    async fn stop_send(&self, job: OutboxJobId);
    /// What the account's sync worker is doing now.
    fn activity(&self, account: AccountId) -> AccountActivity;
    /// Whether the outbox can send the account's mail now.
    fn sending(&self, account: AccountId) -> SendingState;
}
