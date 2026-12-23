//! IMAP and SMTP (spec §2.2, §4, §5). Implemented by `pulse-email` and by
//! `testing::InMemoryMailServer`; both pass
//! `pulse_core::testing::contract::transport`.

use std::ops::RangeInclusive;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;

use super::SendAttempt;
use crate::model::{
    Account, Credentials, Envelope, FetchLimits, FetchedBatch, FlagBatch, FlagChange, Folder,
    FolderStatus, IdleBaseline, IdleOutcome, SendOutcome, UidSearch,
};
use crate::{CoreResult, Timestamp};

/// The longest wait [`MailSession::idle`] allows: RFC 2177 asks clients to
/// re-issue IDLE at least every 29 minutes, since servers may drop it after
/// 30.
pub const MAX_IDLE_WAIT: Duration = Duration::from_secs(29 * 60);

/// Connects to an account's servers.
///
/// Errors of every method here and in [`MailSession`]:
/// - `Network`: the server could not be reached, the connection broke, no
///   byte moved for a whole command timeout, a TLS handshake failed for a
///   reason other than the certificate, or the server said it is busy
///   (`[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]`, `[SERVERBUG]`).
///   [`CoreError::is_transient`](crate::CoreError::is_transient): reconnect
///   with backoff.
/// - `Auth`: the credentials were refused. For OAuth, refresh the token once
///   and retry; otherwise ask the user.
/// - `Protocol`: the server's TLS certificate is not trusted, a STARTTLS
///   endpoint does not offer STARTTLS, or the server refused a command or
///   answered something Pulse cannot parse (malformed, or nested deeper
///   than the parser takes). Retrying the same call will not help: a
///   `Protocol` error from `fetch_messages` comes back for the same range,
///   so narrow the range to find the message and skip it.
///
/// Errors that end a session: after a lost connection, a timeout, a TLS
/// failure (`Network`) or an answer that could not be parsed (`Protocol`)
/// the connection is unusable, and every later call fails with `Network`.
/// Drop the session and connect again. A refusal (`Protocol`, `NotFound`,
/// `Auth`) or `Validation` leaves the session usable.
/// - `NotFound`: the folder does not exist, or its UIDVALIDITY is no longer
///   the one given (the UIDs are void: resync the folder). The error does
///   not say which: the sync engine calls `folder_status` to find out.
/// - `Validation`: the arguments cannot be sent (an empty UID list, a
///   Message-ID with a line break).
///
/// No error message contains mail content, addresses, folder names or
/// server replies.
#[async_trait]
pub trait MailTransport: Send + Sync {
    /// Opens an authenticated IMAP session to `account.imap`.
    async fn connect(
        &self,
        account: &Account,
        credentials: &Credentials,
    ) -> CoreResult<Box<dyn MailSession>>;

    /// Connects and signs in to `account.smtp` and leaves, sending nothing:
    /// whether [`Self::send`] would get as far as the message. Its errors are
    /// those of `send` before the transaction.
    async fn check_sending(&self, account: &Account, credentials: &Credentials) -> CoreResult<()>;

    /// Submits `mime` over a new SMTP connection to `account.smtp`.
    ///
    /// `mime` must already use CRLF line ends only (`MimeCodec::build`
    /// output does): it is also the copy appended to Sent, and the two
    /// must match. A bare CR or LF is still sent as CRLF, as a defence, and
    /// lines starting with `.` are escaped on the wire.
    ///
    /// An error means the transaction never started, so nothing was sent.
    /// The outbox (M2.3) treats them so:
    /// - `Auth`: refresh the OAuth token once and retry; if refused again,
    ///   flag the account for sign-in. The job keeps its attempts.
    /// - `Network`: retry with backoff; the attempt does not count.
    /// - `Protocol`, `Validation`: the account's settings or server need the
    ///   user (untrusted certificate, no STARTTLS); the job waits.
    ///
    /// Once signed in, the transaction's result is classified (spec §5):
    /// - `Accepted`: the server took responsibility for the message.
    /// - `Transient`: nothing was delivered and a retry may work: a 4xx
    ///   reply, or a lost connection or timeout before the end of DATA.
    /// - `Permanent`: a 5xx reply, including any recipient refused with
    ///   5xx. Nothing was delivered.
    /// - `Unknown`: the connection broke or timed out after the end of
    ///   DATA was sent: the message may have been accepted. Never resend
    ///   automatically.
    /// - `Stopped`: `attempt` was stopped before the end of DATA. Nothing
    ///   was delivered.
    ///
    /// `attempt` is told of the bytes sent. Its
    /// [`commit`](SendAttempt::commit) comes right before the end of DATA:
    /// if it refuses, the message is not completed. Until then the caller
    /// may also drop the returned future: the server must not deliver a
    /// message whose end it never got.
    ///
    /// The reply texts in the outcome may contain addresses: they go to the
    /// outbox job's `last_error`, never to logs.
    async fn send(
        &self,
        account: &Account,
        credentials: &Credentials,
        envelope: &Envelope,
        mime: &[u8],
        attempt: &SendAttempt,
    ) -> CoreResult<SendOutcome>;
}

/// An authenticated IMAP connection. Commands run one at a time (`&mut
/// self`). Methods taking `uidvalidity` refuse with `NotFound` when the
/// folder's UIDVALIDITY differs, so a stale UID never touches another
/// message.
#[async_trait]
pub trait MailSession: Send {
    /// The selectable folders. `INBOX` is named `INBOX` whatever case the
    /// server uses. Roles come from SPECIAL-USE (RFC 6154); each role is
    /// given to at most one folder (the first listed), so the list passes
    /// [`Folder::check_list`].
    async fn list_folders(&mut self) -> CoreResult<Vec<Folder>>;

    /// The folder's UIDVALIDITY, UIDNEXT, message count and, with
    /// CONDSTORE, HIGHESTMODSEQ.
    async fn folder_status(&mut self, folder: &str) -> CoreResult<FolderStatus>;

    /// The messages with UIDs in `uids` (both ends inclusive; `u32::MAX`
    /// as the end means "to the newest"), lowest first. A message larger
    /// than `limits.message_bytes` comes as
    /// [`FetchedContent::HeaderOnly`](crate::model::FetchedContent::HeaderOnly),
    /// with its parts listed. When the whole bodies would pass
    /// `limits.batch_bytes`, the batch ends early: `through` says where.
    /// Messages are not marked `\Seen`. A range past the newest UID is
    /// empty (the adapter filters IMAP's `n:*` quirk), and so is a range
    /// whose start is past its end. A message the server listed but did
    /// not send is in `unavailable`.
    async fn fetch_messages(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        limits: FetchLimits,
    ) -> CoreResult<FetchedBatch>;

    /// Flags of the messages in `uids`; with `changed_since` (a stored
    /// HIGHESTMODSEQ) and CONDSTORE, only those changed since then. Empty
    /// ranges are treated as in [`Self::fetch_messages`].
    async fn fetch_flags(
        &mut self,
        folder: &str,
        uids: RangeInclusive<u32>,
        changed_since: Option<u64>,
    ) -> CoreResult<FlagBatch>;

    /// The raw, still transfer-encoded body of one MIME part
    /// (`BODY.PEEK[<part_path>]`, IMAP numbering as in
    /// [`AttachmentMeta::part_path`](crate::model::AttachmentMeta)).
    /// `NotFound` if the message or part is gone.
    async fn fetch_part(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uid: u32,
        part_path: &str,
    ) -> CoreResult<Vec<u8>>;

    /// UIDs of messages that arrived on or after `since`'s day (`UID
    /// SEARCH SINCE`), lowest first: the start of the history window.
    async fn uids_since(&mut self, folder: &str, since: Timestamp) -> CoreResult<UidSearch>;

    /// Adds or removes a flag on `uids`. `Validation` if `uids` is empty.
    async fn store_flags(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        change: FlagChange,
    ) -> CoreResult<()>;

    /// Moves the messages `uids` of `folder` (with `uidvalidity`) to
    /// `target`: UID MOVE (RFC 6851) when the server has it; otherwise UID
    /// COPY, then `\Deleted` and, with UIDPLUS (RFC 4315), `UID EXPUNGE`
    /// of exactly these UIDs. Without UIDPLUS the originals stay flagged
    /// `\Deleted`: a plain EXPUNGE would also remove messages that another
    /// client flagged. UIDs no longer in the folder are skipped.
    ///
    /// `Validation` if `uids` is empty or `target` is `folder`; `NotFound`
    /// if `folder`'s UIDVALIDITY changed, or `folder` or `target` does not
    /// exist (`target` is never created); `Protocol` if the server refuses
    /// the move for another reason (a quota, a read-only folder).
    async fn move_messages(
        &mut self,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
        target: &str,
    ) -> CoreResult<()>;

    /// UIDs of messages whose `Message-ID` header is `<message_id>` (`UID
    /// SEARCH HEADER Message-ID`), lowest first. `message_id` is given
    /// without angle brackets, as Pulse stores it.
    async fn find_by_message_id(&mut self, folder: &str, message_id: &str) -> CoreResult<Vec<u32>>;

    /// Appends `mime` to `folder` (generic IMAP's copy in Sent, spec §5)
    /// with the `\Seen` flag. `mime` uses CRLF line ends only, as for
    /// [`MailTransport::send`]: the bytes are stored as given. `NotFound`
    /// if the folder does not exist: it is never created.
    async fn append(&mut self, folder: &str, mime: &[u8]) -> CoreResult<()>;

    /// Waits in `folder` until the server reports a change, `max_wait`
    /// passes, or `wake` is notified (a permit stored before the call counts).
    /// Returns `Changed` at once when the folder's UIDVALIDITY or UIDNEXT
    /// differ from `synced`: mail that arrived after the caller's last
    /// `folder_status` and before IDLE began is never left waiting.
    /// `max_wait` is capped at [`MAX_IDLE_WAIT`]. Ends IDLE cleanly, so the session stays
    /// usable. Without the IDLE extension it just waits for `max_wait` or
    /// `wake`.
    async fn idle(
        &mut self,
        folder: &str,
        synced: IdleBaseline,
        max_wait: Duration,
        wake: &Notify,
    ) -> CoreResult<IdleOutcome>;

    /// Logs out. Errors are ignored by callers: the connection is closed
    /// either way.
    async fn logout(&mut self) -> CoreResult<()>;

    /// Whether an earlier error ended this session, so that every later
    /// call would fail with `Network` (see [`MailTransport`]). A refusal
    /// leaves it open. Callers drop a closed session and connect again,
    /// and keep an open one: reconnecting after every refusal would hammer
    /// a server that is refusing because it is busy.
    fn is_closed(&self) -> bool;
}
