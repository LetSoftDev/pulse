//! Read marks and stars, kept in step with the server in both directions
//! (ADR 0016, 0040).

use async_trait::async_trait;

use crate::model::{MessageFlags, ServerMark};
use crate::{AccountId, ConversationId, CoreResult, MessageId};

/// Which messages are read and which have a star, here and on the server.
///
/// For every server copy of a message the store knows two things about each
/// [`Mark`](crate::model::Mark) besides the message's own state: the flag
/// the server last had there (or that it is not known), and whether a mark
/// made here still waits to be pushed. Only a *change* of the server's flag
/// is taken over, and never while that mark of the message waits: the
/// user's own choice here wins until the server has it.
///
/// A known message found at a new place
/// ([`MessageRepo::ingest`](crate::ports::MessageRepo::ingest)) whose flag
/// there differs from its state here:
///
/// - has a mark waiting: that mark is queued for the new copy too;
/// - has the flag there: it was read, or got its star, elsewhere, and so it
///   is here;
/// - is unread there, and the folder has an older copy (a lower UID) last
///   known as read: it came back unread (a snooze, or moved away and
///   back), and becomes unread;
/// - lacks the flag there otherwise (its folder was rebuilt, or it is one
///   more copy): it stays read or keeps its star, and the mark is queued
///   for the new copy.
///
/// The user's own messages are always read, so only stars go for them.
#[async_trait]
pub trait MarkRepo: Send + Sync {
    /// Marks every incoming message read and resets the unread count. In
    /// the same transaction, queues the marks for every server copy of
    /// those messages ([`Self::marks_to_push`]), so a mark made
    /// offline or before a quit still reaches the server. Returns the
    /// messages that were unread, oldest first. `NotFound` if missing.
    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>>;
    /// Marks the newest incoming message unread, so the conversation shows
    /// as unread, and queues the mark like [`Self::mark_read`]. `None`,
    /// changing nothing, if that message is unread already or there is no
    /// incoming message. `NotFound` if the conversation is missing.
    async fn mark_unread(&self, id: ConversationId) -> CoreResult<Option<MessageId>>;
    /// Puts a star on the message, or takes it off, and queues the mark like
    /// [`Self::mark_read`]. Returns its conversation; `None` if that was its
    /// state already. `NotFound` if the message is missing.
    async fn set_starred(&self, id: MessageId, starred: bool)
    -> CoreResult<Option<ConversationId>>;
    /// The marks of `account` the server does not have yet, each with the
    /// message's state now: the read marks, then the stars, each by folder,
    /// then UIDVALIDITY, then UID.
    async fn marks_to_push(&self, account: AccountId) -> CoreResult<Vec<ServerMark>>;
    /// The server took `marks`: they are what it has now, and leave the
    /// queue, except one whose message was marked the other way meanwhile,
    /// which stays queued. Unknown locations are ignored.
    async fn marks_pushed(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()>;
    /// The server will never take `marks` (a read-only or rebuilt folder):
    /// they leave the queue like pushed ones, but the server keeps the
    /// flag it had (if it was not known: the opposite one), so the
    /// messages keep their state here.
    async fn marks_refused(&self, account: AccountId, marks: &[ServerMark]) -> CoreResult<()>;
    /// Takes over what the server says about the messages in `folder` (with
    /// `uidvalidity`): `flags` holds each UID and its flags. A
    /// message whose flag there changed since the server last
    /// told becomes read or unread, or gets or loses its star, unless that
    /// mark of it waits to be pushed. A flag heard for the first time only
    /// ever marks read or puts a star. Unknown UIDs are ignored, and so is
    /// `\Seen` of outgoing mail. Returns the
    /// conversations where that changed something, in no particular order.
    async fn apply_server_flags(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        flags: &[(u32, MessageFlags)],
    ) -> CoreResult<Vec<ConversationId>>;
}
