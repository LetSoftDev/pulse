//! The unit of work a sync step hands to the store (spec §4).

use std::fmt;

use crate::model::{FolderCursor, IncomingMessage};
use crate::rules::{Filing, file_message, resolve_message_id};
use crate::{AccountId, ConversationId, EmailAddress, MessageId, Timestamp};

/// A message with its resolved id and filing decision, ready to store.
///
/// Build it with the filing rules ([`FiledMessage::new`], which calls
/// `file_message`), never by hand, so that `filing` and the headers agree.
///
/// `Debug` omits the Message-ID, which usually names the sender's domain.
#[derive(Clone, PartialEq, Eq)]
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

impl fmt::Debug for FiledMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FiledMessage")
            .field("filing", &self.filing)
            .field("incoming", &self.incoming)
            .finish_non_exhaustive()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{OWNER, addr, incoming};

    #[test]
    fn filed_message_debug_hides_the_message_id() {
        let mut message = incoming("m1@anna.example", "anna@anna.example", &[OWNER], 1_000);
        message.headers.list_id = Some("<news.anna.example>".into());
        let filed = FiledMessage::new(&addr(OWNER), message);
        let debug = format!("{filed:?}");
        assert!(!debug.contains("anna.example"), "{debug}");
        assert!(!debug.contains("m1@"), "{debug}");
        assert!(debug.contains("Direct"), "{debug}");
    }
}
