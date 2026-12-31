//! A message the user writes (spec §5), before `MimeCodec::build` turns it
//! into MIME.

use std::fmt;

use crate::model::{Message, Reaction};
use crate::rules::{is_fallback_message_id, reply_references};
use crate::views::preview_of;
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
    /// The user, with the address they write from.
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
    /// What it puts on the message it answers, if it is a reaction
    /// ([`Self::into_reaction`]).
    pub reaction: Option<OutgoingReaction>,
    /// Goes under the text, above what is quoted or forwarded.
    pub signature: Option<String>,
    /// New message, reply or forward.
    pub composition: Composition,
    /// Files to attach.
    pub attachments: Vec<OutgoingAttachment>,
    /// The sender's public key, to go along with the message (`Autocrypt`).
    pub key: Option<Vec<u8>>,
}

/// A reaction to send. No `Debug`: it repeats a message.
#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingReaction {
    /// The emoji.
    pub reaction: Reaction,
    /// The first line of the message it is put on; empty if it has none, or
    /// must not be repeated ([`Message::may_be_quoted`]).
    pub on: String,
}

/// The subject of an encrypted message as others see it (RFC 9788).
const HIDDEN_SUBJECT: &str = "[...]";

impl OutgoingMessage {
    /// This reply as a `reaction` to the message it answers. Of what that one
    /// says it repeats a line at most, for people whose program knows no
    /// reactions.
    #[must_use]
    pub fn into_reaction(self, reaction: Reaction) -> Self {
        let on = match &self.composition {
            Composition::Reply {
                original: Some(original),
                ..
            } => preview_of(&original.body_text),
            _ => String::new(),
        };
        Self {
            body_text: reaction.text(),
            reaction: Some(OutgoingReaction { reaction, on }),
            signature: None,
            composition: self.composition.place(),
            ..self
        }
    }

    /// What an encrypted message shows on its way: who writes to whom, when,
    /// and its place in the thread. Not the subject, the text or the files.
    #[must_use]
    pub fn envelope(&self) -> Self {
        Self {
            message_id: self.message_id.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            cc: self.cc.clone(),
            bcc: self.bcc.clone(),
            date: self.date,
            subject: self.subject.as_ref().map(|_| HIDDEN_SUBJECT.to_owned()),
            body_text: String::new(),
            reaction: None,
            signature: None,
            composition: self.composition.place(),
            attachments: Vec::new(),
            key: self.key.clone(),
        }
    }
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
    /// A reply: threads under the original and quotes it, unless that
    /// would give away what was encrypted ([`Message::may_be_quoted`]).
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
    /// `encrypted`: the reply will be.
    #[must_use]
    pub fn reply_to(original: &Message, encrypted: bool) -> Self {
        let id = Some(original.message_id_header.as_str()).filter(|id| !is_fallback_message_id(id));
        Self::Reply {
            in_reply_to: id.map(str::to_owned),
            references: reply_references(&original.references, id),
            original: original
                .may_be_quoted(encrypted)
                .then(|| OriginalMessage::from_message(original)),
        }
    }

    /// The same place in the thread, without anybody's text.
    fn place(&self) -> Self {
        match self {
            Self::Reply {
                in_reply_to,
                references,
                ..
            } => Self::Reply {
                in_reply_to: in_reply_to.clone(),
                references: references.clone(),
                original: None,
            },
            Self::Continuation { references } => Self::Continuation {
                references: references.clone(),
            },
            Self::New | Self::Forward { .. } => Self::New,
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
#[path = "outgoing_tests.rs"]
mod tests;
