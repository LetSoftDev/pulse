//! The address line of a chat with a person who has several (ADR 0036): over
//! the message where the address they write from, or get mail at, changes.

use std::collections::HashMap;

use pulse_core::rules::correspondent;
use pulse_core::views::MessageView;
use pulse_core::{EmailAddress, MessageId};

use crate::view::timeline::{TimelineItem, insert_over};

/// Puts the addresses of the `person` between the bubbles of `messages` in
/// `items`: over the first one, and wherever another address goes on. Nothing
/// for a person with one address, which the header shows.
pub fn fill(items: &mut Vec<TimelineItem>, messages: &[MessageView], person: &[EmailAddress]) {
    if person.len() > 1 {
        insert_over(items, changes(messages, person));
    }
}

/// The messages that get a line over them.
fn changes(messages: &[MessageView], person: &[EmailAddress]) -> HashMap<MessageId, TimelineItem> {
    let mut lines = HashMap::new();
    let mut current = None;
    for message in messages.iter().map(|view| &view.message) {
        let address = correspondent(message, person);
        if address.is_some() && address != current {
            current = address;
            let shown = address.map(ToString::to_string).unwrap_or_default();
            lines.insert(message.id, TimelineItem::Address(shown));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use pulse_core::testing::fixtures::{addr, mailbox};
    use pulse_core::{Mailbox, Timestamp};

    use super::*;
    use crate::i18n::EN;
    use crate::view::test_support::message;
    use crate::view::timeline::build;

    const WORK: &str = "anna@work.example";
    const HOME: &str = "anna@home.example";

    fn came_from(address: &str) -> MessageView {
        let mut view = message("m@x.example", Timestamp::from_millis(0), false);
        view.message.from = Mailbox::new(addr(address), None);
        view
    }

    fn went_to(address: &str) -> MessageView {
        let mut view = message("m@x.example", Timestamp::from_millis(0), true);
        view.message.to = vec![mailbox(address, None)];
        view
    }

    /// The timeline as addresses and `-` for a bubble.
    fn shown(messages: &[MessageView], person: &[&str]) -> Vec<String> {
        let person: Vec<_> = person.iter().map(|address| addr(address)).collect();
        let now = Timestamp::from_millis(0);
        let mut items = build(messages, None, now, &TimeZone::UTC, &EN);
        fill(&mut items, messages, &person);
        let lines = items.into_iter().filter_map(|item| match item {
            TimelineItem::Address(address) => Some(address),
            TimelineItem::Message(_) => Some("-".to_owned()),
            _ => None,
        });
        lines.collect()
    }

    #[test]
    fn a_line_stands_where_the_address_changes() {
        let messages = [
            came_from(WORK),
            went_to(WORK),
            went_to(HOME),
            came_from(HOME),
            // It names no address of theirs: the line says nothing new.
            went_to("ben@pulse.example"),
            came_from(HOME),
            came_from(WORK),
        ];
        assert_eq!(
            shown(&messages, &[WORK, HOME]),
            [WORK, "-", "-", HOME, "-", "-", "-", "-", WORK, "-"]
        );
    }

    #[test]
    fn one_address_needs_no_line() {
        assert_eq!(shown(&[came_from(WORK)], &[WORK]), ["-"]);
        assert_eq!(shown(&[came_from(WORK)], &[]), ["-"]);
    }
}
