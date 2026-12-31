//! Reactions as a conversation page shows them, on the message they are about.

use std::fmt;

use crate::model::{JoinedAddress, Message, OutboxJob, Reaction};
use crate::rules::main_address;
use crate::{EmailAddress, Mailbox, MessageId};

/// One emoji that one person put on a message.
///
/// `Debug` hides who and what.
#[derive(Clone, PartialEq, Eq)]
pub struct ReactionView {
    /// The emoji.
    pub emoji: String,
    /// Whose it is.
    pub from: Mailbox,
    /// Whether it is the user's.
    pub own: bool,
    /// The mail it came or goes with.
    pub message: MessageId,
    /// The outbox job of that mail, while it has one: see
    /// [`MessageView::outbox`](super::MessageView::outbox).
    pub outbox: Option<OutboxJob>,
}

impl fmt::Debug for ReactionView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReactionView")
            .field("own", &self.own)
            .field("message", &self.message)
            .field("outbox", &self.outbox)
            .finish_non_exhaustive()
    }
}

/// What the `reactions` to one message put on it, oldest first. A person puts
/// each emoji on it once, from whichever of their addresses (`joined`), and at
/// most [`Reaction::MAX`]. `job` finds the outbox job of a mail.
pub(crate) fn put_on_message(
    reactions: &[&Message],
    joined: &[JoinedAddress],
    job: impl Fn(MessageId) -> Option<OutboxJob>,
) -> Vec<ReactionView> {
    // `None` for the user, who may have several addresses too.
    let person = |view: &ReactionView| -> Option<EmailAddress> {
        (!view.own).then(|| main_address(joined, &view.from.address).clone())
    };
    let mut shown: Vec<ReactionView> = Vec::new();
    for message in reactions {
        for emoji in message.reaction.iter().flat_map(Reaction::emoji) {
            let view = ReactionView {
                emoji: emoji.to_owned(),
                from: message.from.clone(),
                own: message.is_outgoing(),
                message: message.id,
                outbox: job(message.id),
            };
            let who = person(&view);
            let theirs: Vec<_> = shown.iter().filter(|other| person(other) == who).collect();
            let repeated = theirs.iter().any(|other| other.emoji == view.emoji);
            if !repeated && theirs.len() < Reaction::MAX {
                shown.push(view);
            }
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FiledMessage;
    use crate::testing::fixtures::{self, OWNER, addr};
    use crate::{AccountId, ConversationId};

    const ANNA: &str = "anna@pulse.example";
    const ANNA_AT_WORK: &str = "anna@work.example";

    fn reaction(from: &str, emoji: &str) -> Message {
        let id = format!("{emoji}.{from}");
        let message = fixtures::reaction(&id, from, &[OWNER], "m@x.example", emoji, 1);
        let filed = FiledMessage::new(&[addr(OWNER)], message);
        Message::from_filed(&filed, AccountId::new(), ConversationId::new())
    }

    fn shown(reactions: &[Message], joined: &[JoinedAddress]) -> Vec<(String, String)> {
        let reactions: Vec<&Message> = reactions.iter().collect();
        put_on_message(&reactions, joined, |_| None)
            .into_iter()
            .map(|view| (view.from.address.to_string(), view.emoji))
            .collect()
    }

    fn put(from: &str, emoji: &str) -> (String, String) {
        (from.to_owned(), emoji.to_owned())
    }

    #[test]
    fn a_person_puts_each_emoji_once() {
        let mails = [
            reaction(ANNA, "👍 🎉"),
            reaction(OWNER, "👍"),
            reaction(ANNA_AT_WORK, "👍"),
            reaction(ANNA, "👍"),
        ];
        assert_eq!(
            shown(&mails, &[]),
            [
                put(ANNA, "👍"),
                put(ANNA, "🎉"),
                put(OWNER, "👍"),
                put(ANNA_AT_WORK, "👍")
            ]
        );
        let joined = [JoinedAddress {
            address: addr(ANNA_AT_WORK),
            main: addr(ANNA),
        }];
        assert_eq!(shown(&mails, &joined).len(), 3, "one person");
    }

    #[test]
    fn there_is_an_end_to_what_one_person_puts() {
        let mails: Vec<Message> = ('\u{1F600}'..='\u{1F640}')
            .map(|emoji| reaction(ANNA, &emoji.to_string()))
            .chain([reaction(OWNER, "👍")])
            .collect();
        let shown = shown(&mails, &[]);
        assert_eq!(shown.len(), Reaction::MAX + 1);
        assert_eq!(shown.last(), Some(&put(OWNER, "👍")));
    }

    #[test]
    fn debug_hides_who_and_what() {
        let mail = reaction(ANNA, "👍");
        let views = put_on_message(&[&mail], &[], |_| None);
        let debug = format!("{views:?}");
        assert!(!debug.contains("anna") && !debug.contains("👍"), "{debug}");
    }
}
