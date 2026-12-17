//! The persistent outbox (spec §5): sends survive restarts and are never
//! sent twice by accident.

use std::fmt;

use async_trait::async_trait;

use crate::model::{FiledMessage, OutboxJob, OutboxState};
use crate::{AccountId, BlobId, CoreResult, MessageId, OutboxJobId, Timestamp};

/// A message the user just sent, ready to queue.
///
/// `Debug` shows only the account and the blob; the message redacts itself
/// but is left out to keep logs short.
#[derive(Clone, PartialEq, Eq)]
pub struct QueuedSend {
    /// The sending account.
    pub account_id: AccountId,
    /// The local copy, filed by [`FiledMessage::new`]; must be outgoing.
    pub message: FiledMessage,
    /// The built MIME message in the [`BlobStore`](crate::ports::BlobStore),
    /// so a retry sends exactly the same bytes (same Message-ID).
    pub mime_blob: BlobId,
    /// "Now": when the job is due and the conversation's creation time.
    pub now: Timestamp,
}

impl fmt::Debug for QueuedSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueuedSend")
            .field("account_id", &self.account_id)
            .field("mime_blob", &self.mime_blob)
            .finish_non_exhaustive()
    }
}

/// Outbox jobs and the status of their local messages, changed together so
/// the chat never shows a status the outbox disagrees with.
///
/// A job goes with its message: deleting the message, its conversation or
/// its account deletes the job too. Code that deletes messages must
/// therefore refuse while the job is `Sending` or `Uncertain` (M2.3), or
/// the only record that the mail may be out is lost.
///
/// The job's MIME blob: deleting the message or its conversation leaves it
/// for the orphan GC;
/// [`delete_account`](crate::ports::AccountRepo::delete_account) returns it
/// to the caller to delete.
///
/// Contract: `pulse_core::testing::contract::store` (outbox cases).
#[async_trait]
pub trait OutboxRepo: Send + Sync {
    /// Files `send.message` into its conversation like
    /// [`MessageRepo::ingest`](crate::ports::MessageRepo::ingest), with
    /// status `Sending`, and queues a job for it, due at `send.now`; one
    /// transaction. `Validation` if the message is not outgoing or its
    /// Message-ID is already stored in the account; `NotFound` if the
    /// account is missing.
    async fn enqueue(&self, send: &QueuedSend) -> CoreResult<OutboxJob>;
    /// The job; `NotFound` if missing.
    async fn outbox_job(&self, id: OutboxJobId) -> CoreResult<OutboxJob>;
    /// The job of a local message, if it has one (a message whose job was
    /// removed after sending has none).
    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>>;
    /// Jobs the worker should act on at `now` ([`OutboxJob::is_due`]),
    /// earliest `next_attempt_at` first, then oldest; at most `limit`.
    async fn due_jobs(&self, now: Timestamp, limit: u32) -> CoreResult<Vec<OutboxJob>>;
    /// Every job in `state`, oldest first. At startup the worker recovers
    /// the `Sending` ones; the UI lists the `Failed` and `Uncertain` ones.
    async fn jobs_in_state(&self, state: OutboxState) -> CoreResult<Vec<OutboxJob>>;
    /// The earliest `next_attempt_at` of a `Queued` or `Uncertain` job, so
    /// the worker knows when to wake up; `None` if nothing is scheduled.
    async fn next_attempt_at(&self) -> CoreResult<Option<Timestamp>>;
    /// Stores the job's new state, attempts, schedule and last error, and
    /// sets its message's status to [`OutboxJob::message_status`].
    /// Compare-and-set: only if the stored job is still in `expected`, so a
    /// user's retry and the worker cannot overwrite each other.
    /// `Validation` if it is not, or if no operation of [`OutboxJob`] leads
    /// from `expected` to `job.state` ([`OutboxState::may_become`]);
    /// `NotFound` if the job is missing.
    ///
    /// The check compares states only. A job that went `Failed` → `Queued`
    /// → `Sending` → `Failed` between the caller's read and this write
    /// passes it (the ABA problem), and the write then replaces the newer
    /// attempt count and error. Each step is a legal move, so the job cannot
    /// reach a state the machine forbids; if a caller ever needs to detect
    /// this, add a `revision` column that every save increments.
    async fn save_job(&self, job: &OutboxJob, expected: OutboxState) -> CoreResult<()>;
    /// Deletes an `Accepted` job and returns its MIME blob for the caller to
    /// delete; the message stays, `Sent`. `Validation` in any other state:
    /// the job is the only record that the mail may still go out.
    /// `NotFound` if missing.
    async fn remove_job(&self, id: OutboxJobId) -> CoreResult<BlobId>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{OWNER, addr, incoming};

    #[test]
    fn queued_send_debug_hides_the_message() {
        let message = incoming("out@pulse.example", OWNER, &["anna@pulse.example"], 1);
        let send = QueuedSend {
            account_id: AccountId::new(),
            message: FiledMessage::new(&addr(OWNER), message),
            mime_blob: BlobId::new(),
            now: Timestamp::from_millis(1),
        };
        let debug = format!("{send:?}");
        assert!(!debug.contains("anna"), "{debug}");
        assert!(!debug.contains("out@"), "{debug}");
        assert!(debug.contains("mime_blob"), "{debug}");
    }
}
