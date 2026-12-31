//! Reactions to messages (ADR 0038): on which message the user may put one.

use std::collections::HashSet;

use crate::EmailAddress;
use crate::model::{Direction, Encryption, Message, MessageKind};
use crate::rules::{Parties, is_fallback_message_id};

/// The most people a message was sent to that takes a reaction: each of them
/// gets a mail for it, and many a mail program shows it as one.
const MAX_READERS: usize = 20;

/// Whether the user, whose addresses are `own`, may put a reaction on
/// `target`: they can read it, others know it by its id, and it was sent to
/// them and not too many others, by no list or program.
#[must_use]
pub fn may_react(target: &Message, own: &[EmailAddress]) -> bool {
    let is_own = |address: &EmailAddress| own.contains(address);
    let readers: HashSet<&EmailAddress> = target
        .to
        .iter()
        .chain(&target.cc)
        .map(|reader| &reader.address)
        .collect();
    let addressed = match target.direction {
        Direction::Outgoing => true,
        Direction::Incoming => readers.iter().any(|reader| is_own(reader)),
    };
    let on_its_way = target.status.is_unfinished();
    addressed
        && !on_its_way
        && readers.len() <= MAX_READERS
        && target.kind != MessageKind::Bulk
        && target.reaction.is_none()
        && target.encryption.is_none_or(|how| how.is_read())
        && !is_fallback_message_id(&target.message_id_header)
        && !Parties::from(target).others(own).is_empty()
}

/// Whether `reaction` may be shown on `target`, the message it names, where
/// nothing says how it came. What was put on an encrypted message has to be
/// signed: the mail server could write the rest. It stands alone then, with
/// the mark every message has.
#[must_use]
pub fn may_stand_on(reaction: &Message, target: &Message) -> bool {
    match reaction.encryption {
        Some(how) => how == Encryption::Signed,
        None => target.encryption.is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FiledMessage, IncomingMessage, MessageStatus, Reaction};
    use crate::testing::fixtures::{OWNER, addr, incoming, mailbox};
    use crate::{AccountId, ConversationId};

    const ANNA: &str = "anna@pulse.example";

    fn stored(message: IncomingMessage) -> Message {
        let filed = FiledMessage::new(&[addr(OWNER)], message);
        Message::from_filed(&filed, AccountId::new(), ConversationId::new())
    }

    fn may(message: &Message) -> bool {
        may_react(message, &[addr(OWNER)])
    }

    #[test]
    fn a_message_between_people_takes_one() {
        assert!(may(&stored(incoming("a@x.example", ANNA, &[OWNER], 1))));
        assert!(may(&stored(incoming("b@x.example", OWNER, &[ANNA], 1))));
        let mut copy = incoming("c@x.example", ANNA, &["ben@pulse.example"], 1);
        copy.cc = vec![mailbox(OWNER, None)];
        assert!(may(&stored(copy)));
    }

    #[test]
    fn one_not_written_to_the_user_does_not() {
        let blind = incoming("a@x.example", ANNA, &["ben@pulse.example"], 1);
        assert!(!may(&stored(blind)));
        let note = incoming("b@x.example", OWNER, &[OWNER], 1);
        assert!(!may(&stored(note)), "nobody would get it");
    }

    #[test]
    fn a_newsletter_and_a_crowd_do_not() {
        let mut letter = incoming("a@x.example", ANNA, &[OWNER], 1);
        letter.headers.list_unsubscribe = true;
        assert!(!may(&stored(letter)));

        let crowd = |others: usize| {
            let mut message = incoming("b@x.example", ANNA, &[OWNER], 1);
            let guest = |n| mailbox(&format!("guest{n}@pulse.example"), None);
            message.cc = (0..others).map(guest).collect();
            stored(message)
        };
        assert!(may(&crowd(MAX_READERS - 1)));
        assert!(!may(&crowd(MAX_READERS)));
    }

    #[test]
    fn one_nobody_could_match_or_read_does_not() {
        let mut nameless = incoming("a@x.example", ANNA, &[OWNER], 1);
        nameless.message_id = None;
        assert!(!may(&stored(nameless)));

        let plain = stored(incoming("b@x.example", ANNA, &[OWNER], 1));
        let mut sealed = plain.clone();
        sealed.encryption = Some(Encryption::NoKey);
        assert!(!may(&sealed));
        sealed.encryption = Some(Encryption::Signed);
        assert!(may(&sealed));

        let mut reaction = plain;
        reaction.reaction = Reaction::parse("👍");
        assert!(!may(&reaction));

        let mut waiting = stored(incoming("c@x.example", OWNER, &[ANNA], 1));
        waiting.status = MessageStatus::Sending;
        assert!(!may(&waiting));
    }
}
