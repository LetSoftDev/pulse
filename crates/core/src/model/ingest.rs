//! The unit of work a sync step hands to the store (spec §4).

use crate::model::{FolderCursor, IncomingMessage};
use crate::rules::{Filing, file_message, resolve_message_id};
use crate::{AccountId, ConversationId, EmailAddress, MessageId, Timestamp};

/// A message with its resolved id and filing decision, ready to store.
///
/// Build it with the filing rules ([`FiledMessage::new`], which calls
/// `file_message`), never by hand, so that `filing` and the headers agree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FiledMessage {
    /// Normalized `Message-ID` or the fallback id.
    pub message_id_header: String,
    /// Where it goes.
    pub filing: Filing,
    /// The message itself.
    pub incoming: IncomingMessage,
}

impl FiledMessage {
    /// Applies the filing rules to `incoming` for the account `owner`.
    #[must_use]
    pub fn new(owner: &EmailAddress, incoming: IncomingMessage) -> Self {
        let message_id_header = resolve_message_id(&incoming);
        let filing = file_message(&incoming, &message_id_header, owner);
        Self {
            message_id_header,
            filing,
            incoming,
        }
    }
}

/// Messages plus the advanced folder cursor, stored in **one transaction**
/// so a crash never leaves the cursor ahead of the data.
///
/// One folder per batch (it carries one cursor). `received_at` comes from
/// `Clock::now()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IngestBatch {
    /// The account.
    pub account_id: AccountId,
    /// Messages in the order they should be stored.
    pub messages: Vec<FiledMessage>,
    /// The cursor to save with them, if this batch came from a folder sync.
    pub cursor: Option<FolderCursor>,
    /// "Now", used as the creation time of new conversations.
    pub received_at: Timestamp,
}

/// What an ingest changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IngestOutcome {
    /// New messages, in batch order.
    pub inserted: Vec<MessageId>,
    /// Messages that were already stored (only their location was added).
    pub duplicates: u32,
    /// Conversations that received new messages, in first-touched order.
    pub conversations: Vec<ConversationId>,
}
