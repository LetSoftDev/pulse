//! The persistent outbox (spec §5): sends survive restarts and are never
//! sent twice by accident.

use std::fmt;

use async_trait::async_trait;

use crate::model::{Draft, FiledMessage, OutboxJob, OutboxState};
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
    /// "Now": when the job and, if it is new, the conversation are created.
    pub now: Timestamp,
    /// When the job is due: `now`, or later while the user may still take
    /// the message back.
    pub due: Timestamp,
    /// The time the user chose for it (*Send later*): `due` is the same.
    pub send_at: Option<Timestamp>,
    /// The `updated_at` of the draft the message was made from: that
    /// draft is deleted in the same transaction. A draft saved since (the
    /// user kept typing) stays. Blobs are the caller's to delete: it knows
    /// which ones the MIME now holds.
    pub clears_draft: Option<Timestamp>,
    /// What the user wrote; `None` for a forward, whose text is made up of
    /// more than that.
    pub typed: Option<Typed>,
}

/// The composer's text, reply target and signature, kept with the job until it is
/// done, so that taking the message back returns exactly them. The local
/// copy would not do: it is the MIME parsed back, which moves whatever looks
/// like a quote out of the text, and in a thread every message answers
/// another. No `Debug`: it is mail text.
#[derive(Clone, PartialEq, Eq)]
pub struct Typed {
    /// The text.
    pub text: String,
    /// The message the user chose to answer.
    pub reply_to: Option<MessageId>,
    /// Whether they took the signature off.
    pub unsigned: bool,
}

impl fmt::Debug for QueuedSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueuedSend")
            .field("account_id", &self.account_id)
            .field("mime_blob", &self.mime_blob)
            .field("send_at", &self.send_at)
            .field("clears_draft", &self.clears_draft)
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
/// [`delete_account_batch`](crate::ports::AccountRepo::delete_account_batch)
/// returns it to the caller to delete.
///
/// Contract: `pulse_core::testing::contract::store` (outbox cases).
#[async_trait]
pub trait OutboxRepo: Send + Sync {
    /// Files `send.message` into its conversation like
    /// [`MessageRepo::ingest`](crate::ports::MessageRepo::ingest), with
    /// status `Sending`, and queues a job for it, due at `send.due`; one
    /// transaction. `Validation` if the message is not outgoing or its
    /// Message-ID is already stored in the account; `NotFound` if the
    /// account is missing.
    async fn enqueue(&self, send: &QueuedSend) -> CoreResult<OutboxJob>;
    /// The job; `NotFound` if missing.
    async fn outbox_job(&self, id: OutboxJobId) -> CoreResult<OutboxJob>;
    /// The job of a local message, if it has one (a message whose job was
    /// removed after sending has none).
    async fn job_for_message(&self, message: MessageId) -> CoreResult<Option<OutboxJob>>;
    /// The jobs of the messages `ids` that have one, in no particular
    /// order.
    async fn jobs_for_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<OutboxJob>>;
    /// Jobs of `accounts` the worker should act on at `now`
    /// ([`OutboxJob::is_due`]), earliest `next_attempt_at` first, then
    /// oldest; at most `limit`. Only the accounts the worker may work on
    /// are passed, so due jobs of a stopped account never fill the batch.
    async fn due_jobs(
        &self,
        now: Timestamp,
        limit: u32,
        accounts: &[AccountId],
    ) -> CoreResult<Vec<OutboxJob>>;
    /// Every job in `state`, oldest first. At startup the worker recovers
    /// the `Sending` ones; the UI lists the `Failed` and `Uncertain` ones.
    async fn jobs_in_state(&self, state: OutboxState) -> CoreResult<Vec<OutboxJob>>;
    /// The earliest `next_attempt_at` of a `Queued` or `Uncertain` job of
    /// `accounts`, so the worker knows when to wake up; `None` if nothing
    /// is scheduled.
    async fn next_attempt_at(&self, accounts: &[AccountId]) -> CoreResult<Option<Timestamp>>;
    /// How many jobs of `account` are in `state`. The UI asks before
    /// deleting an account with `Uncertain` jobs: deleting it drops the
    /// only record that those messages may have gone out.
    async fn count_jobs(&self, account: AccountId, state: OutboxState) -> CoreResult<u32>;
    /// Stores the job's new state, attempts, schedule and last error, and
    /// sets its message's status to [`OutboxJob::message_status`].
    /// Compare-and-set: only if the stored job is still in `expected`, so a
    /// user's retry and the worker cannot overwrite each other.
    /// `Validation` if it is not, or if no operation of [`OutboxJob`] leads
    /// from `expected` to `job.state` ([`OutboxState::may_become`]);
    /// `NotFound` if the job is missing.
    ///
    /// The message takes the date [`OutboxJob::message_date`] says, and
    /// its conversation's last date follows; once it is `Accepted`, a
    /// reminder that came before that date ends
    /// ([`Conversation::scheduled_message_sent`](crate::model::Conversation::scheduled_message_sent)).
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
    /// The user's cancel (spec §2.3): deletes the job and its local
    /// message and puts `returned` (the message's text, Bcc and files)
    /// back into the conversation's draft, in one transaction, so the
    /// text is never lost; `None` for a reaction, which leaves nothing to
    /// put back. What the user typed ([`QueuedSend::typed`]), if
    /// kept, takes the place of `returned`'s text, reply target and
    /// `unsigned`; the target only while the conversation holds it. An existing draft keeps its text and gets
    /// `returned` added after it ([`Draft::merged_with`]); a draft that
    /// replied to the cancelled message no longer does. Returns the job's
    /// MIME blob for the caller to delete. Only while
    /// [`OutboxJob::can_cancel`] (`Queued` or `Failed`); `Validation`
    /// otherwise, or if `returned` is for another conversation. `NotFound`
    /// if the job is missing.
    async fn cancel_job(&self, id: OutboxJobId, returned: Option<&Draft>) -> CoreResult<BlobId>;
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
            message: FiledMessage::new(&[addr(OWNER)], message),
            mime_blob: BlobId::new(),
            now: Timestamp::from_millis(1),
            due: Timestamp::from_millis(1),
            send_at: None,
            clears_draft: None,
            typed: Some(Typed {
                text: "Secret plan".into(),
                reply_to: None,
                unsigned: false,
            }),
        };
        let debug = format!("{send:?}");
        assert!(!debug.contains("anna"), "{debug}");
        assert!(!debug.contains("out@"), "{debug}");
        assert!(!debug.contains("Secret plan"), "{debug}");
        assert!(debug.contains("mime_blob"), "{debug}");
    }
}
