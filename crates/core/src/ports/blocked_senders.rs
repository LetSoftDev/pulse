//! The store port of the senders the user blocked (ADR 0034).

use async_trait::async_trait;

use crate::{CoreResult, EmailAddress};

/// The blocked senders. An address is blocked on every account at once. One
/// of the user's own never is: storing an account with it, or giving it to
/// one, unblocks it.
///
/// A conversation is *quiet* if it is direct and its peer is blocked, or if
/// it is a thread with mail from others, all of them blocked, and none of the
/// user's own; an emoji on a message (ADR 0038) is no mail here. While somebody is blocked, the store keeps new mail
/// ([`MessageRepo::ingest`](crate::ports::MessageRepo::ingest), the outbox's
/// copy, [`AccountRepo::update_account`](crate::ports::AccountRepo::update_account))
/// from showing a quiet conversation, in whatever order the mail comes:
///
/// - A direct conversation with them is archived as soon as it is made.
/// - A message from them is recorded with
///   [`Conversation::record_blocked_message`](crate::model::Conversation::record_blocked_message);
///   the first message of a thread also applies
///   [`Conversation::begun_by_blocked`](crate::model::Conversation::begun_by_blocked).
/// - The user's own message in a quiet archived thread applies
///   [`Conversation::no_longer_quiet`](crate::model::Conversation::no_longer_quiet).
/// - Of the conversations mail was moved to because the user's addresses
///   changed, the direct ones with a blocked peer are archived, and so are
///   the quiet threads made for it. One that was quiet and is not any more
///   comes back, and one made for mail of a quiet one does not take over
///   that it was archived.
///
/// Taking a message away (a cancelled send, a deletion) hides nothing: what
/// the user has in the list stays there.
#[async_trait]
pub trait BlockedSenderRepo: Send + Sync {
    /// Every blocked address, in order.
    async fn blocked_senders(&self) -> CoreResult<Vec<EmailAddress>>;
    /// Blocks `address`, and archives every conversation that is quiet
    /// because of it: a pin and a reminder end.
    async fn block_sender(&self, address: &EmailAddress) -> CoreResult<()>;
    /// Unblocks `address`, and brings every conversation back from the
    /// archive that was quiet because of it. Nothing happens if it is not
    /// blocked.
    async fn unblock_sender(&self, address: &EmailAddress) -> CoreResult<()>;
}
