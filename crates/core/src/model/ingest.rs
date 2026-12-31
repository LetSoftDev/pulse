//! The unit of work a sync step hands to the store (spec §4).

use std::fmt;

use crate::model::{Direction, FolderCursor, IncomingMessage, UnreadableMessage};
use crate::rules::{Filing, file_message, normalize_message_id, resolve_message_id};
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
    /// Applies the filing rules to `incoming` for the user, whose addresses
    /// are `own` ([`Account::own_addresses`](crate::model::Account::own_addresses)).
    ///
    /// First it normalizes `incoming.references` and drops entries that are
    /// empty or contain a line break: one bad header must not fail the
    /// whole batch (and so block the folder's sync forever), and storage
    /// cannot round-trip such entries.
    #[must_use]
    pub fn new(own: &[EmailAddress], mut incoming: IncomingMessage) -> Self {
        incoming.references = valid_references(&incoming.references);
        let message_id_header = resolve_message_id(&incoming);
        let filing = file_message(&incoming, &message_id_header, own);
        if incoming.in_reply_to.is_none() {
            incoming.reaction = None;
        }
        // Only the owner's own copy may name its blind recipients; on mail
        // someone else sent the header is a client's leak or a forgery.
        if filing.direction != Direction::Outgoing {
            incoming.bcc.clear();
        }
        Self {
            message_id_header,
            filing,
            incoming,
        }
    }
}

/// The normalized references that can be stored, in their original order.
fn valid_references(references: &[String]) -> Vec<String> {
    references
        .iter()
        .filter_map(|reference| normalize_message_id(reference))
        .filter(|reference| !reference.contains(['\r', '\n']))
        .collect()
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
/// `Clock::now()`. [`crate::services::IngestService`] enforces the one-folder
/// and same-account rules, so sync code goes through the service rather than
/// calling [`crate::ports::MessageRepo::ingest`] directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IngestBatch {
    /// The account.
    pub account_id: AccountId,
    /// Messages in the order they should be stored.
    pub messages: Vec<FiledMessage>,
    /// Messages of the same folder that could not be read: recorded
    /// with the cursor that moves past them.
    pub unreadable: Vec<UnreadableMessage>,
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
    /// Conversations whose unread count changed because a known message
    /// was found at a new place, read or unread there.
    pub remarked: Vec<ConversationId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{OWNER, addr, incoming, reaction};

    #[test]
    fn filed_message_debug_hides_the_message_id() {
        let mut message = incoming("m1@anna.example", "anna@anna.example", &[OWNER], 1_000);
        message.headers.list_id = Some("<news.anna.example>".into());
        let filed = FiledMessage::new(&[addr(OWNER)], message);
        let debug = format!("{filed:?}");
        assert!(!debug.contains("anna.example"), "{debug}");
        assert!(!debug.contains("m1@"), "{debug}");
        assert!(debug.contains("Direct"), "{debug}");
    }

    /// A `Bcc` header on mail someone else sent is not the owner's to
    /// know (a misbehaving client, or a forged header): only the owner's
    /// own copy keeps it (review M-5).
    #[test]
    fn only_the_owners_own_mail_keeps_its_bcc() {
        let bcc = vec![crate::testing::fixtures::mailbox(
            "dana@pulse.example",
            None,
        )];
        let mut received = incoming("m3@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        received.bcc.clone_from(&bcc);
        let filed = FiledMessage::new(&[addr(OWNER)], received);
        assert!(filed.incoming.bcc.is_empty());
        let mut own = incoming("m4@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
        own.bcc.clone_from(&bcc);
        let filed = FiledMessage::new(&[addr(OWNER)], own);
        assert_eq!(filed.incoming.bcc, bcc);
    }

    #[test]
    fn a_reaction_to_nothing_is_a_message() {
        let mut mail = reaction("r@x.example", "anna@x.example", &[OWNER], "m@x", "👍", 1);
        let own = [addr(OWNER)];
        let filed = FiledMessage::new(&own, mail.clone());
        assert!(filed.incoming.reaction.is_some());
        mail.in_reply_to = None;
        let filed = FiledMessage::new(&own, mail);
        assert_eq!(filed.incoming.reaction, None);
    }

    #[test]
    fn filed_message_normalizes_references_before_filing() {
        let mut message = incoming(
            "m2@pulse.example",
            "anna@pulse.example",
            &[OWNER, "marek@pulse.example"],
            1_000,
        );
        message.references = vec!["<>".into(), "a\nb".into(), " <root@pulse.example> ".into()];
        let filed = FiledMessage::new(&[addr(OWNER)], message);
        assert_eq!(filed.incoming.references, vec!["root@pulse.example"]);
        assert_eq!(
            filed.filing.key,
            crate::model::ConversationKey::Thread {
                root: "root@pulse.example".into()
            },
            "broken entries do not hide the thread root"
        );
    }
}
