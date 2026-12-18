//! Stored messages.

use std::fmt;

use crate::model::{Attachment, FiledMessage};
use crate::redact::FolderName;
use crate::{AccountId, ConversationId, Mailbox, MessageId, Timestamp};

string_enum! {
    /// Whether the account owner sent or received a message.
    pub enum Direction {
        /// Received from someone else.
        Incoming => "in",
        /// Sent by the account owner.
        Outgoing => "out",
    }
}

string_enum! {
    /// The kind of a message, decided from its own headers (spec §3.1).
    pub enum MessageKind {
        /// Exactly one other participant.
        Direct => "direct",
        /// More than one other participant.
        Multi => "multi",
        /// Mailing list, newsletter or automated sender.
        Bulk => "bulk",
    }
}

string_enum! {
    /// What the UI shows about a message's delivery (spec §5).
    pub enum MessageStatus {
        /// An incoming message.
        Received => "received",
        /// Queued or being sent.
        Sending => "sending",
        /// Accepted by the server (not "delivered" or "read").
        Sent => "sent",
        /// Not sent; the user may try again.
        Failed => "failed",
        /// The result is unknown; the user decides whether to send again.
        Uncertain => "uncertain",
    }
}

/// Where a message lives on the server. One message can live in several
/// folders (Gmail's INBOX and All Mail) without being stored twice.
///
/// `Debug` hides the folder name (except `INBOX`): users name folders after
/// people and projects.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct MessageLocation {
    /// Folder (mailbox) name.
    pub folder: String,
    /// The folder's UIDVALIDITY when the UID was seen.
    pub uidvalidity: u32,
    /// The message UID in that folder.
    pub uid: u32,
}

/// A stored message.
#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    /// Identifier.
    pub id: MessageId,
    /// Owning account.
    pub account_id: AccountId,
    /// Conversation it is filed into.
    pub conversation_id: ConversationId,
    /// The `Message-ID` header without angle brackets (or a fallback id).
    pub message_id_header: String,
    /// The `In-Reply-To` header.
    pub in_reply_to: Option<String>,
    /// The `References` header, oldest first.
    pub references: Vec<String>,
    /// Sent or received.
    pub direction: Direction,
    /// Direct, multi-party or bulk.
    pub kind: MessageKind,
    /// Delivery status shown in the UI.
    pub status: MessageStatus,
    /// Sender.
    pub from: Mailbox,
    /// `To` recipients.
    pub to: Vec<Mailbox>,
    /// `Cc` recipients.
    pub cc: Vec<Mailbox>,
    /// `Bcc` recipients, known only for the owner's own messages (see
    /// [`IncomingMessage::bcc`](crate::model::IncomingMessage)). Never
    /// used by reply-all.
    pub bcc: Vec<Mailbox>,
    /// The `Date` header.
    pub date: Timestamp,
    /// Subject.
    pub subject: Option<String>,
    /// New text of the message (quote removed), shown in the bubble.
    pub body_text: String,
    /// The quoted part split off from the body.
    pub quoted_text: Option<String>,
    /// Original HTML, sanitized only when rendered ("Show original").
    pub body_html: Option<String>,
    /// The message has HTML too large to keep (see
    /// [`IncomingMessage::html_omitted`](crate::model::IncomingMessage)),
    /// so `body_html` is `None`.
    pub html_omitted: bool,
    /// See [`IncomingMessage::partial`](crate::model::IncomingMessage).
    pub partial: bool,
    /// Read by the user.
    pub seen: bool,
    /// Attachments.
    pub attachments: Vec<Attachment>,
}

impl fmt::Debug for MessageLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageLocation")
            .field("folder", &FolderName(&self.folder))
            .field("uidvalidity", &self.uidvalidity)
            .field("uid", &self.uid)
            .finish()
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("id", &self.id)
            .field("conversation_id", &self.conversation_id)
            .field("direction", &self.direction)
            .field("kind", &self.kind)
            .field("status", &self.status)
            .field("date", &self.date)
            .finish_non_exhaustive()
    }
}

impl Message {
    /// Builds the stored message for a filed one. Incoming mail is
    /// `Received`; outgoing mail found on the server is `Sent` and read.
    /// A message with `html_omitted` keeps no `body_html`.
    #[must_use]
    pub fn from_filed(
        filed: &FiledMessage,
        account_id: AccountId,
        conversation_id: ConversationId,
    ) -> Self {
        let id = MessageId::new();
        let incoming = &filed.incoming;
        let outgoing = filed.filing.direction == Direction::Outgoing;
        Self {
            id,
            account_id,
            conversation_id,
            message_id_header: filed.message_id_header.clone(),
            in_reply_to: incoming.in_reply_to.clone(),
            references: incoming.references.clone(),
            direction: filed.filing.direction,
            kind: filed.filing.kind,
            status: if outgoing {
                MessageStatus::Sent
            } else {
                MessageStatus::Received
            },
            from: incoming.from.clone(),
            to: incoming.to.clone(),
            cc: incoming.cc.clone(),
            bcc: incoming.bcc.clone(),
            date: incoming.date,
            subject: incoming.subject.clone(),
            body_text: incoming.body_text.clone(),
            quoted_text: incoming.quoted_text.clone(),
            // The flag says the HTML was not kept, so a parser that set it
            // but left HTML behind must not store it; one rule here keeps
            // every store consistent (SQLite also enforces it with a CHECK).
            body_html: incoming
                .body_html
                .clone()
                .filter(|_| !incoming.html_omitted),
            html_omitted: incoming.html_omitted,
            partial: incoming.partial,
            seen: incoming.seen || outgoing,
            attachments: incoming
                .attachments
                .iter()
                .map(|meta| Attachment::from_meta(meta.clone(), id))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EmailAddress;
    use crate::model::{HeaderFacts, IncomingMessage};

    fn mailbox(address: &str) -> Mailbox {
        Mailbox::new(EmailAddress::parse(address).unwrap(), None)
    }

    fn filed(from: &str, to: &str, seen: bool) -> FiledMessage {
        let incoming = IncomingMessage {
            message_id: Some("m1@pulse.example".into()),
            in_reply_to: None,
            references: Vec::new(),
            from: mailbox(from),
            to: vec![mailbox(to)],
            cc: Vec::new(),
            bcc: Vec::new(),
            date: Timestamp::from_millis(5),
            subject: None,
            body_text: "hi".into(),
            quoted_text: None,
            body_html: None,
            html_omitted: false,
            partial: false,
            headers: HeaderFacts::default(),
            seen,
            attachments: Vec::new(),
            location: None,
        };
        let owner = EmailAddress::parse("me@pulse.example").unwrap();
        FiledMessage::new(&owner, incoming)
    }

    #[test]
    fn location_debug_hides_the_folder_name() {
        let location = MessageLocation {
            folder: "Clients/Anna Novak".into(),
            uidvalidity: 7,
            uid: 42,
        };
        let debug = format!("{location:?}");
        assert!(!debug.contains("Anna"), "{debug}");
        assert!(!debug.contains("Clients"), "{debug}");
        assert!(debug.contains("42"), "{debug}");
        assert!(debug.contains('7'), "{debug}");
    }

    #[test]
    fn location_debug_shows_the_inbox() {
        let location = MessageLocation {
            folder: "Inbox".into(),
            uidvalidity: 7,
            uid: 42,
        };
        let debug = format!("{location:?}");
        assert!(debug.contains("Inbox"), "{debug}");
    }

    #[test]
    fn outgoing_mail_is_sent_and_read() {
        let message = Message::from_filed(
            &filed("me@pulse.example", "anna@pulse.example", false),
            AccountId::new(),
            ConversationId::new(),
        );
        assert_eq!(message.direction, Direction::Outgoing);
        assert_eq!(message.status, MessageStatus::Sent);
        assert!(message.seen);
    }

    #[test]
    fn incoming_mail_is_received_and_keeps_the_server_seen_flag() {
        let unread = Message::from_filed(
            &filed("anna@pulse.example", "me@pulse.example", false),
            AccountId::new(),
            ConversationId::new(),
        );
        assert_eq!(unread.status, MessageStatus::Received);
        assert!(!unread.seen);
    }
}
