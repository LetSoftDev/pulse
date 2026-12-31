//! A message as delivered by the mail transport, before it is filed.

use std::fmt;

use crate::model::{
    AttachmentMeta, ContentDigest, Encryption, MessageFlags, MessageLocation, Reaction, SentKey,
};
use crate::{Mailbox, Timestamp};

/// Header facts used to recognise bulk mail (spec §3.1). The MIME parser
/// extracts them; the core decides what they mean.
///
/// `Debug` shows only which headers are present: their values (a list id
/// names the sender's domain) are mail content.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HeaderFacts {
    /// The `List-Id` header.
    pub list_id: Option<String>,
    /// Whether a `List-Unsubscribe` header is present.
    pub list_unsubscribe: bool,
    /// The `Precedence` header.
    pub precedence: Option<String>,
    /// The `Auto-Submitted` header.
    pub auto_submitted: Option<String>,
    /// Whether it is a delivery report (RFC 3464): a server says what
    /// became of a message the user sent.
    pub delivery_report: bool,
    /// The sender's public key, as they wrote it into the `Autocrypt` header
    /// (Autocrypt Level 1). `None` if the header is missing, malformed or
    /// names another address than the sender's.
    pub autocrypt: Option<SentKey>,
}

/// A parsed message from the server (or a local outgoing one).
#[derive(Clone, PartialEq, Eq)]
pub struct IncomingMessage {
    /// The `Message-ID` header, if present (normalization is done by the core).
    pub message_id: Option<String>,
    /// The `In-Reply-To` header, normalized.
    pub in_reply_to: Option<String>,
    /// The `References` header, oldest first.
    ///
    /// [`FiledMessage::new`](crate::model::FiledMessage::new) normalizes the
    /// ids and drops entries that are empty or contain a line break, so the
    /// parser may pass the header's ids as they are.
    pub references: Vec<String>,
    /// Sender.
    pub from: Mailbox,
    /// `To` recipients.
    pub to: Vec<Mailbox>,
    /// `Cc` recipients.
    pub cc: Vec<Mailbox>,
    /// `Bcc` recipients: only in the sender's own copy (a local outgoing
    /// message, or a Sent copy another client kept them in).
    /// [`FiledMessage::new`](crate::model::FiledMessage::new) drops them
    /// from mail the owner did not send. They never take part in grouping
    /// or replies.
    pub bcc: Vec<Mailbox>,
    /// The `Date` header.
    pub date: Timestamp,
    /// Subject.
    pub subject: Option<String>,
    /// New text, quote removed.
    pub body_text: String,
    /// Quoted text split off from the body.
    pub quoted_text: Option<String>,
    /// What it puts on the message it answers, if it is a reaction (ADR
    /// 0038): the text says the same then, and there is nothing else in it.
    /// The parser may set it on mail that answers none;
    /// [`FiledMessage::new`](crate::model::FiledMessage::new) drops it.
    pub reaction: Option<Reaction>,
    /// Original HTML part, if any.
    pub body_html: Option<String>,
    /// The message has HTML too large to keep, so `body_html` is `None`:
    /// the UI offers the original (.eml) instead.
    pub html_omitted: bool,
    /// The message was too large to fetch whole: the body comes from its
    /// text part (if one was small enough) and the attachments from the
    /// server's part list. The original (.eml) is fetched on demand.
    pub partial: bool,
    /// How far reading it got if it is encrypted. The parser only sees that
    /// it is (`NoKey`, or `NotLoaded` for a partial message) and leaves out
    /// the text and files;
    /// [`MailReader`](crate::services::MailReader) decrypts it.
    pub encryption: Option<Encryption>,
    /// See [`Message::content_digest`](crate::model::Message). The parser
    /// leaves it empty.
    pub content_digest: Option<ContentDigest>,
    /// See [`Message::quotable`](crate::model::Message). The parser leaves
    /// it out.
    pub quotable: bool,
    /// Bulk-mail header facts.
    pub headers: HeaderFacts,
    /// The server's `\Seen` flag.
    pub seen: bool,
    /// The server's `\Flagged` flag: the user's star.
    pub starred: bool,
    /// Attachment metadata.
    pub attachments: Vec<AttachmentMeta>,
    /// Where it was found on the server; `None` for local outgoing mail.
    pub location: Option<MessageLocation>,
}

impl IncomingMessage {
    /// The flags it was found with that Pulse keeps in step with the server.
    #[must_use]
    pub fn flags(&self) -> MessageFlags {
        MessageFlags {
            seen: self.seen,
            flagged: self.starred,
            ..MessageFlags::default()
        }
    }
}

impl fmt::Debug for HeaderFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeaderFacts")
            .field("has_list_id", &self.list_id.is_some())
            .field("list_unsubscribe", &self.list_unsubscribe)
            .field("has_precedence", &self.precedence.is_some())
            .field("has_auto_submitted", &self.auto_submitted.is_some())
            .field("delivery_report", &self.delivery_report)
            .field("autocrypt", &self.autocrypt)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for IncomingMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IncomingMessage")
            .field("date", &self.date)
            .field("location", &self.location)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_facts_debug_hides_header_values() {
        let facts = HeaderFacts {
            list_id: Some("<news.shop.example>".into()),
            list_unsubscribe: true,
            precedence: Some("bulk".into()),
            auto_submitted: Some("auto-generated".into()),
            delivery_report: false,
            autocrypt: Some(SentKey {
                key: b"key".to_vec(),
                asks: false,
            }),
        };
        let debug = format!("{facts:?}");
        assert!(!debug.contains("shop.example"), "{debug}");
        assert!(!debug.contains("bulk"), "{debug}");
        assert!(!debug.contains("auto-generated"), "{debug}");
    }
}
