//! A message the user writes (spec §5), before `MimeCodec::build` turns it
//! into MIME.

use std::fmt;

use crate::model::Message;
use crate::rules::{is_fallback_message_id, reply_references};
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
    /// Blind copy recipients: they get the mail through the SMTP envelope
    /// only. The built MIME never names them (no `Bcc` header), so no
    /// recipient, Bcc ones included, learns of them (RFC 5322 §3.6.3).
    pub bcc: Vec<Mailbox>,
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
            .field("bcc", &self.bcc.len())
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
    /// A reply: threads under the original and quotes it, unless that was
    /// encrypted: its text must not get into mail that is not.
    Reply {
        /// The original's Message-ID; `None` when it had none of its own,
        /// so the reply carries no `In-Reply-To`.
        in_reply_to: Option<String>,
        /// The thread's Message-IDs, from [`reply_references`].
        references: Vec<String>,
        /// What the quote shows; `None` for no quote.
        original: Option<OriginalMessage>,
    },
    /// The next message of a chat: it threads under the last one, but
    /// answers no message in particular (no `In-Reply-To`, no quote).
    Continuation {
        /// The thread's Message-IDs, from [`reply_references`].
        references: Vec<String>,
    },
    /// A forward: a new thread that carries the original inline.
    Forward {
        /// What the forwarded block shows.
        original: OriginalMessage,
    },
}

impl Composition {
    /// A reply to `original`, threaded with its Message-ID and references.
    ///
    /// An original without a Message-ID is stored under a local fallback id
    /// (ADR 0003). That id is not sent: other clients cannot know it, and it
    /// is a hash of the content. The reply then threads by the original's
    /// own `References` only.
    #[must_use]
    pub fn reply_to(original: &Message) -> Self {
        let id = Some(original.message_id_header.as_str()).filter(|id| !is_fallback_message_id(id));
        Self::Reply {
            in_reply_to: id.map(str::to_owned),
            references: reply_references(&original.references, id),
            original: original
                .encryption
                .is_none()
                .then(|| OriginalMessage::from_message(original)),
        }
    }

    /// The message after `last` in the same chat.
    #[must_use]
    pub fn continuation_of(last: &Message) -> Self {
        let id = Some(last.message_id_header.as_str()).filter(|id| !is_fallback_message_id(id));
        Self::Continuation {
            references: reply_references(&last.references, id),
        }
    }

    /// A forward of `original`, with the text it quoted in turn: the
    /// recipient was not there for the earlier messages.
    #[must_use]
    pub fn forward(original: &Message) -> Self {
        let mut whole = OriginalMessage::from_message(original);
        if let Some(quoted) = &original.quoted_text {
            whole.body_text = format!("{}\n\n{quoted}", whole.body_text.trim_end());
        }
        Self::Forward { original: whole }
    }
}

impl fmt::Debug for Composition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::New => "New",
            Self::Reply { .. } => "Reply",
            Self::Continuation { .. } => "Continuation",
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
    /// Its own text; in a forward, the text it quoted in turn too.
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
        stored(Some("parent@pulse.example"))
    }

    /// A message from Anna inside a thread, with the given Message-ID.
    fn stored(message_id: Option<&str>) -> Message {
        let mut incoming = incoming(
            "parent@pulse.example",
            "anna@pulse.example",
            &[OWNER],
            1_000,
        );
        incoming.message_id = message_id.map(str::to_owned);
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
        assert_eq!(in_reply_to.as_deref(), Some("parent@pulse.example"));
        assert_eq!(references, ["root@pulse.example", "parent@pulse.example"]);
        assert_eq!(original.unwrap().body_text, "secret numbers");
    }

    /// What was encrypted must not get into mail that is not.
    #[test]
    fn a_reply_does_not_quote_an_encrypted_message() {
        let mut message = original();
        message.encryption = Some(crate::model::Encryption::Signed);
        let Composition::Reply {
            in_reply_to,
            original,
            ..
        } = Composition::reply_to(&message)
        else {
            panic!("not a reply");
        };
        assert_eq!(in_reply_to.as_deref(), Some("parent@pulse.example"));
        assert!(original.is_none());
    }

    #[test]
    fn a_reply_never_names_the_local_fallback_id() {
        let original = stored(None);
        assert!(is_fallback_message_id(&original.message_id_header));
        let Composition::Reply {
            in_reply_to,
            references,
            ..
        } = Composition::reply_to(&original)
        else {
            panic!("not a reply");
        };
        assert_eq!(in_reply_to, None);
        assert_eq!(references, ["root@pulse.example"]);
    }

    #[test]
    fn a_forward_carries_the_quoted_text_and_a_reply_does_not() {
        let mut message = original();
        message.body_text = "Agreed, see below.\n".into();
        message.quoted_text = Some("> The figures".into());
        let Composition::Forward { original } = Composition::forward(&message) else {
            panic!("not a forward");
        };
        assert_eq!(original.body_text, "Agreed, see below.\n\n> The figures");
        let Composition::Reply { original, .. } = Composition::reply_to(&message) else {
            panic!("not a reply");
        };
        assert_eq!(original.unwrap().body_text, "Agreed, see below.\n");
    }

    #[test]
    fn debug_hides_people_text_and_file_names() {
        let message = OutgoingMessage {
            message_id: "new@pulse.example".into(),
            from: mailbox(OWNER, None),
            to: vec![mailbox("anna@pulse.example", Some("Anna"))],
            cc: Vec::new(),
            bcc: Vec::new(),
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
