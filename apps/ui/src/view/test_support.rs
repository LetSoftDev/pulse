//! Message builders for the view tests.

use pulse_core::model::{Direction, Message, MessageKind, MessageStatus};
use pulse_core::views::MessageView;
use pulse_core::{AccountId, ConversationId, EmailAddress, Mailbox, MessageId, Timestamp};

/// A read message from Anna (or the user, when `outgoing`) with
/// `Message-ID` `header`, two lines of text, dated `date`.
pub fn message(header: &str, date: Timestamp, outgoing: bool) -> MessageView {
    let conversation = ConversationId::new();
    let message = Message {
        id: MessageId::new(),
        account_id: AccountId::new(),
        conversation_id: conversation,
        message_id_header: header.to_owned(),
        in_reply_to: None,
        references: Vec::new(),
        direction: if outgoing {
            Direction::Outgoing
        } else {
            Direction::Incoming
        },
        kind: MessageKind::Direct,
        status: if outgoing {
            MessageStatus::Sent
        } else {
            MessageStatus::Received
        },
        from: Mailbox::new(
            EmailAddress::parse("anna@pulse.example").unwrap_or_else(|_| panic!()),
            Some("Anna".into()),
        ),
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        date,
        subject: None,
        body_text: format!("Text of {header}\nsecond line"),
        quoted_text: None,
        body_html: None,
        html_omitted: false,
        partial: false,
        seen: true,
        attachments: Vec::new(),
    };
    MessageView {
        message,
        outbox: None,
    }
}
