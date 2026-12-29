//! What a decrypted message says about itself, and whether the message it
//! came in says the same (ADR 0029).

use std::collections::BTreeSet;

use crate::model::{IncomingMessage, Message, MessageContent};
use crate::rules::normalize_message_id;
use crate::{EmailAddress, Mailbox, Timestamp};

/// What was encrypted, parsed
/// ([`MimeCodec::parse_content`](crate::ports::MimeCodec::parse_content)).
#[derive(Clone, PartialEq, Eq)]
pub struct DecryptedContent {
    /// What the message says.
    pub content: MessageContent,
    /// Who wrote it to whom.
    pub header: ProtectedHeader,
}

/// What the inside of an encrypted message says about the header around it
/// (RFC 9788). Not every mail program writes that, or all of it. No `Debug`:
/// it names people.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProtectedHeader {
    /// Who wrote the message.
    pub from: Option<EmailAddress>,
    /// Whom it is to, `To` and `Cc` together. `None` if it has neither.
    pub readers: Option<Vec<EmailAddress>>,
    /// The message it answers.
    pub in_reply_to: Option<String>,
    /// The first message of the thread, by `References`.
    pub thread: Option<String>,
    /// Whether the whole header is inside, so that a field it does not have
    /// was not there. Otherwise that says nothing.
    pub complete: bool,
}

/// What Pulse shows and files an encrypted message by. Whoever carried it
/// could have written that. No `Debug`: it names people.
pub struct ShownHeader {
    from: EmailAddress,
    readers: BTreeSet<String>,
    in_reply_to: Option<String>,
    thread: Option<String>,
    /// The date of the message.
    pub date: Timestamp,
}

impl ShownHeader {
    fn new(
        from: &Mailbox,
        readers: [&[Mailbox]; 2],
        ids: (Option<&String>, &[String]),
        date: Timestamp,
    ) -> Self {
        let readers = readers.into_iter().flatten();
        Self {
            from: from.address.clone(),
            readers: readers
                .map(|reader| reader.address.as_str().to_owned())
                .collect(),
            in_reply_to: ids.0.and_then(|id| normalize_message_id(id)),
            thread: ids.1.iter().find_map(|id| normalize_message_id(id)),
            date,
        }
    }

    /// Whether nobody but the user, whose addresses are `own`, got it, as
    /// far as it says.
    #[must_use]
    pub fn is_only_to(&self, own: &[EmailAddress]) -> bool {
        let is_own = |reader: &String| own.iter().any(|own| own.as_str() == reader);
        self.readers.iter().all(is_own)
    }
}

impl From<&IncomingMessage> for ShownHeader {
    fn from(message: &IncomingMessage) -> Self {
        let ids = (message.in_reply_to.as_ref(), &message.references[..]);
        Self::new(&message.from, [&message.to, &message.cc], ids, message.date)
    }
}

impl From<&Message> for ShownHeader {
    fn from(message: &Message) -> Self {
        let ids = (message.in_reply_to.as_ref(), &message.references[..]);
        Self::new(&message.from, [&message.to, &message.cc], ids, message.date)
    }
}

impl ProtectedHeader {
    /// Whether `outside` tells the same as far as this says something.
    /// Otherwise somebody put what was once written to other people, or as
    /// another answer, into a message of their own.
    #[must_use]
    pub fn fits(&self, outside: &ShownHeader) -> bool {
        let from = self.from.as_ref().is_none_or(|from| *from == outside.from);
        let readers = match &self.readers {
            Some(named) => {
                let named: BTreeSet<_> = named.iter().map(EmailAddress::as_str).collect();
                outside.readers.iter().map(String::as_str).eq(named)
            }
            None => !self.complete || outside.readers.is_empty(),
        };
        from && readers
            && self.says(self.in_reply_to.as_ref(), outside.in_reply_to.as_ref())
            && self.says(self.thread.as_ref(), outside.thread.as_ref())
    }

    /// Whether it says whom the message is to.
    #[must_use]
    pub const fn names_readers(&self) -> bool {
        self.complete || self.readers.is_some()
    }

    fn says(&self, inside: Option<&String>, outside: Option<&String>) -> bool {
        inside == outside || (inside.is_none() && !self.complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::{OWNER, addr, incoming, mailbox};

    const ANNA: &str = "anna@pulse.example";

    /// What somebody did to the message on its way.
    type Change = (&'static str, fn(&mut IncomingMessage));

    fn outside() -> IncomingMessage {
        IncomingMessage {
            cc: vec![mailbox("ben@pulse.example", None)],
            in_reply_to: Some("q1@pulse.example".into()),
            references: vec!["r1@pulse.example".into(), "q1@pulse.example".into()],
            ..incoming("m1@pulse.example", ANNA, &[OWNER], 0)
        }
    }

    fn inside() -> ProtectedHeader {
        ProtectedHeader {
            from: Some(addr(ANNA)),
            readers: Some(vec![addr("ben@pulse.example"), addr(OWNER)]),
            in_reply_to: Some("q1@pulse.example".into()),
            thread: Some("r1@pulse.example".into()),
            complete: true,
        }
    }

    fn fits(inside: &ProtectedHeader, change: fn(&mut IncomingMessage)) -> bool {
        let mut outside = outside();
        change(&mut outside);
        inside.fits(&ShownHeader::from(&outside))
    }

    #[test]
    fn it_fits_the_message_it_was_written_for() {
        assert!(fits(&inside(), |_| {}));
        assert!(fits(&ProtectedHeader::default(), |_| {}), "it says none");
    }

    #[test]
    fn another_sender_reader_or_thread_does_not_fit() {
        let changes: [Change; 7] = [
            ("sender", |m| m.from = mailbox(OWNER, None)),
            ("one more reader", |m| m.to.push(m.from.clone())),
            ("one reader less", |m| m.cc.clear()),
            ("another question", |m| m.in_reply_to = Some("q2@x".into())),
            ("no question", |m| m.in_reply_to = None),
            ("another thread", |m| m.references[0] = "r2@x".into()),
            ("no thread", |m| m.references.clear()),
        ];
        for complete in [true, false] {
            let inside = ProtectedHeader {
                complete,
                ..inside()
            };
            for (what, change) in changes {
                assert!(!fits(&inside, change), "{what}");
            }
        }
    }

    /// Only a program that says it wrote everything is taken at its word for
    /// what is missing.
    #[test]
    fn what_a_whole_header_lacks_must_not_stand_outside() {
        let changes: [Change; 3] = [
            ("readers", |m| {
                (m.in_reply_to, m.references) = (None, vec![])
            }),
            ("question", |m| {
                (m.to, m.cc, m.references) = (vec![], vec![], vec![]);
            }),
            ("thread", |m| {
                (m.to, m.cc, m.in_reply_to) = (vec![], vec![], None);
            }),
        ];
        let header = |complete| ProtectedHeader {
            complete,
            ..ProtectedHeader::default()
        };
        for (what, change) in changes {
            assert!(!fits(&header(true), change), "{what}");
            assert!(fits(&header(false), change), "{what}");
        }
        // `To: undisclosed-recipients:;` names nobody, and that counts.
        let nobody = ProtectedHeader {
            readers: Some(Vec::new()),
            ..ProtectedHeader::default()
        };
        assert!(!fits(&nobody, |_| {}));
    }
}
