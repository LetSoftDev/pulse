//! Blocked senders in an open chat (ADR 0034): what a message of a thread
//! offers, and what a chat with one of them does not.

use pulse_core::EmailAddress;
use pulse_core::model::Direction;
use pulse_core::views::MessageView;

use crate::view::timeline::TimelineItem;

/// What the menu of a message offers about its sender. No `Debug`: it holds
/// an address.
#[derive(Clone, PartialEq, Eq)]
pub struct BlockOffer {
    /// The sender.
    pub sender: EmailAddress,
    /// Whether they are blocked: *Unblock sender* then.
    pub blocked: bool,
}

/// Puts the offers on the bubbles of a thread's incoming `messages`. In a
/// chat with one person its own menu says it.
pub(super) fn fill_offers(
    items: &mut [TimelineItem],
    messages: &[MessageView],
    blocked: &[EmailAddress],
) {
    for item in items {
        let TimelineItem::Message(bubble) = item else {
            continue;
        };
        let mut messages = messages.iter().map(|view| &view.message);
        bubble.block = messages
            .find(|message| message.id == bubble.id && message.direction == Direction::Incoming)
            .map(|message| BlockOffer {
                sender: message.from.address.clone(),
                blocked: blocked.contains(&message.from.address),
            });
    }
}

/// Takes *Reply* off every bubble: a chat with a blocked person has no
/// composer.
pub fn without_reply(items: &mut [TimelineItem]) {
    for item in items {
        if let TimelineItem::Message(bubble) = item {
            bubble.can_reply = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use pulse_core::{Mailbox, Timestamp};

    use super::*;
    use crate::i18n::EN;
    use crate::view::test_support::message;
    use crate::view::timeline::build;

    #[test]
    fn only_messages_that_came_offer_to_block() {
        let spam = EmailAddress::parse("win@casino.example").unwrap();
        let at = Timestamp::from_millis(1_000);
        let mut from_spam = message("s@x.example", at, false);
        from_spam.message.from = Mailbox::new(spam.clone(), None);
        let messages = [
            from_spam,
            message("a@x.example", at, false),
            message("o@x.example", at, true),
        ];
        let mut items = build(&messages, None, at, &TimeZone::UTC, &EN);
        fill_offers(&mut items, &messages, &[spam]);
        without_reply(&mut items);
        let bubbles: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message(bubble) => Some(bubble),
                _ => None,
            })
            .collect();
        let offers: Vec<_> = bubbles
            .iter()
            .map(|bubble| bubble.block.as_ref().map(|offer| offer.blocked))
            .collect();
        assert_eq!(offers, [Some(true), Some(false), None]);
        assert!(bubbles.iter().all(|b| !b.can_reply && b.can_delete));
    }
}
