//! A message the user writes (spec §5), before `MimeCodec::build` turns it
//! into MIME.

use std::fmt;

use crate::model::Message;
use crate::rules::reply_references;
use crate::{Mailbox, Timestamp};

/// A message to send. The codec builds MIME from it; the local copy the
/// chat shows is that MIME parsed back, so it matches what recipients get.
///
/// `Debug` shows only the shape: everything else is personal.
#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingMessage {
    /// Its Message-ID without angle brackets, from
    /// [`new_message_id`](crate::rules::new_message_id). Fixed before the
    /// first attempt so retries cannot duplicate the mail (spec §5).
    pub message_id: String,
    /// The account owner.
    pub from: Mailbox,
    /// Recipients.
    pub to: Vec<Mailbox>,
    /// Copy recipients.
    pub cc: Vec<Mailbox>,
    /// When the user pressed Send.
    pub date: Timestamp,
    /// Subject line; a chat message may have none.
    pub subject: Option<String>,
    /// What the user typed.
    pub body_text: String,
    /// New message, reply or forward.
    pub composition: Composition,
    /// Files to attach.
    pub attachments: Vec<OutgoingAttachment>,
}

impl fmt::Debug for OutgoingMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutgoingMessage")
            .field("date", &self.date)
            .field("to", &self.to.len())
            .field("cc", &self.cc.len())
            .field("composition", &self.composition)
            .field("attachments", &self.attachments.len())
            .finish_non_exhaustive()
    }
}

/// How a message relates to an earlier one.
#[derive(Clone, PartialEq, Eq)]
pub enum Composition {
    /// A new message.
    New,
    /// A reply: threads under the original and quotes it.
    Reply {
        /// The original's Message-ID.
        in_reply_to: String,
        /// The thread's Message-IDs, from [`reply_references`].
        references: Vec<String>,
        /// What the quote shows.
        original: OriginalMessage,
    },
    /// A forward: a new thread that carries the original inline.
    Forward {
        /// What the forwarded block shows.
        original: OriginalMessage,
    },
}

impl Composition {
    /// A reply to `original`, threaded with its Message-ID and references.
    #[must_use]
    pub fn reply_to(original: &Message) -> Self {
        Self::Reply {
            in_reply_to: original.message_id_header.clone(),
            references: reply_references(&original.references, &original.message_id_header),
            original: OriginalMessage::from_message(original),
        }
    }

    /// A forward of `original`.
    #[must_use]
    pub fn forward(original: &Message) -> Self {
        Self::Forward {
            original: OriginalMessage::from_message(original),
        }
    }
}

impl fmt::Debug for Composition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::New => "New",
            Self::Reply { .. } => "Reply",
            Self::Forward { .. } => "Forward",
        })
    }
}

/// The parts of an earlier message that a quote or forward shows.
///
/// `Debug` shows only the date.
#[derive(Clone, PartialEq, Eq)]
pub struct OriginalMessage {
    /// Its sender, for "On … Anna wrote:".
    pub from: Mailbox,
    /// Its recipients, for the forwarded header block.
    pub to: Vec<Mailbox>,
    /// Its date.
    pub date: Timestamp,
    /// Its subject.
    pub subject: Option<String>,
    /// Its own text, without the text it quoted in turn.
    pub body_text: String,
}

impl OriginalMessage {
    /// The quotable parts of a stored message.
    #[must_use]
    pub fn from_message(message: &Message) -> Self {
        Self {
            from: message.from.clone(),
            to: message.to.clone(),
            date: message.date,
            subject: message.subject.clone(),
            body_text: message.body_text.clone(),
        }
    }
}

impl fmt::Debug for OriginalMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OriginalMessage")
            .field("date", &self.date)
            .finish_non_exhaustive()
    }
}

/// A file to attach.
///
/// `Debug` shows the type and size, never the name or content.
#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingAttachment {
    /// The name recipients see; the codec makes it safe first.
    pub file_name: String,
    /// MIME type, e.g. `application/pdf`.
    pub mime_type: String,
    /// The bytes.
    pub content: Vec<u8>,
}

impl fmt::Debug for OutgoingAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutgoingAttachment")
            .field("mime_type", &self.mime_type)
            .field("size", &self.content.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FiledMessage;
    use crate::testing::fixtures::{OWNER, addr, incoming, mailbox};
    use crate::{AccountId, ConversationId};

    fn original() -> Message {
        let mut incoming = incoming(
            "parent@pulse.example",
            "anna@pulse.example",
            &[OWNER],
            1_000,
        );
        incoming.subject = Some("Budget for Anna".into());
        incoming.body_text = "secret numbers".into();
        incoming.references = vec!["root@pulse.example".into()];
        let filed = FiledMessage::new(&addr(OWNER), incoming);
        Message::from_filed(&filed, AccountId::new(), ConversationId::new())
    }

    #[test]
    fn reply_threads_under_the_original() {
        let Composition::Reply {
            in_reply_to,
            references,
            original,
        } = Composition::reply_to(&original())
        else {
            panic!("not a reply");
        };
        assert_eq!(in_reply_to, "parent@pulse.example");
        assert_eq!(references, ["root@pulse.example", "parent@pulse.example"]);
        assert_eq!(original.body_text, "secret numbers");
    }

    #[test]
    fn debug_hides_people_text_and_file_names() {
        let message = OutgoingMessage {
            message_id: "new@pulse.example".into(),
            from: mailbox(OWNER, None),
            to: vec![mailbox("anna@pulse.example", Some("Anna"))],
            cc: Vec::new(),
            date: Timestamp::from_millis(5),
            subject: Some("Re: Budget for Anna".into()),
            body_text: "my reply".into(),
            composition: Composition::reply_to(&original()),
            attachments: vec![OutgoingAttachment {
                file_name: "anna-salary.pdf".into(),
                mime_type: "application/pdf".into(),
                content: vec![1, 2, 3],
            }],
        };
        let debug = format!("{message:?}");
        for secret in ["anna", "Anna", "Budget", "reply", "secret", "new@", "me@"] {
            assert!(!debug.contains(secret), "{secret} in {debug}");
        }
        assert!(debug.contains("Reply"), "{debug}");
        let attachment = format!("{:?}", message.attachments[0]);
        assert!(!attachment.contains("anna"), "{attachment}");
        assert!(attachment.contains("application/pdf"), "{attachment}");
        assert_eq!(
            format!("{:?}", Composition::forward(&original())),
            "Forward"
        );
        let quoted = format!("{:?}", OriginalMessage::from_message(&original()));
        assert!(
            !quoted.contains("anna") && !quoted.contains("secret"),
            "{quoted}"
        );
    }
}
