//! Read marks, kept in step with the server in both directions (ADR 0016).

use async_trait::async_trait;

use crate::model::ReadMark;
use crate::{AccountId, ConversationId, CoreResult, MessageId};

/// Which messages are read, here and on the server.
///
/// For every server copy of a message the store knows two things besides
/// the message's own `seen`: the `\Seen` flag the server last had there
/// (or that it is not known), and whether a mark made here still waits to
/// be pushed. Only a *change* of the server's flag is taken over, and
/// never while a mark of that message waits: the user's own choice here
/// wins until the server has it.
///
/// A known incoming message found at a new place
/// ([`MessageRepo::ingest`](crate::ports::MessageRepo::ingest)) whose flag
/// there differs from its state here:
///
/// - has a mark waiting: that mark is queued for the new copy too;
/// - is read there: it was read elsewhere, and becomes read;
/// - is unread there, and the folder has an older copy (a lower UID) last
///   known as read: it came back unread (a snooze, or moved away and
///   back), and becomes unread;
/// - is unread there otherwise (its folder was rebuilt, or it is one more
///   copy): it stays read, and its mark is queued for the new copy.
#[async_trait]
pub trait ReadMarkRepo: Send + Sync {
    /// Marks every incoming message read and resets the unread count. In
    /// the same transaction, queues the marks for every server copy of
    /// those messages ([`Self::read_marks_to_push`]), so a mark made
    /// offline or before a quit still reaches the server. Returns the
    /// messages that were unread, oldest first. `NotFound` if missing.
    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>>;
    /// Marks the newest incoming message unread, so the conversation shows
    /// as unread, and queues the mark like [`Self::mark_read`]. `None`,
    /// changing nothing, if that message is unread already or there is no
    /// incoming message. `NotFound` if the conversation is missing.
    async fn mark_unread(&self, id: ConversationId) -> CoreResult<Option<MessageId>>;
    /// The marks of `account` the server does not have yet, each with the
    /// message's state now, by folder, then UIDVALIDITY, then UID.
    async fn read_marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ReadMark>>;
    /// The server took `marks`: they are what it has now, and leave the
    /// queue, except one whose message was marked the other way meanwhile,
    /// which stays queued. Unknown locations are ignored.
    async fn read_marks_pushed(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()>;
    /// The server will never take `marks` (a read-only or rebuilt folder):
    /// they leave the queue like pushed ones, but the server keeps the
    /// flag it had (if it was not known: the opposite one), so the
    /// messages keep their state here.
    async fn read_marks_refused(&self, account: AccountId, marks: &[ReadMark]) -> CoreResult<()>;
    /// Takes over what the server says about `\Seen` in `folder` (with
    /// `uidvalidity`): `flags` holds each UID and whether it is seen. An
    /// incoming message whose flag there changed since the server last
    /// told becomes read or unread, unless a mark of it waits to be
    /// pushed. A flag heard for the first time only ever marks read.
    /// Unknown UIDs and outgoing mail are ignored. Returns the
    /// conversations whose unread count changed, in no particular order.
    async fn apply_server_seen(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, bool)],
    ) -> CoreResult<Vec<ConversationId>>;
}
