//! Who wrote each message of a thread, and the offer to block them. A chat with one person needs none:
//! its header says who.

use pulse_core::model::Direction;
use pulse_core::views::MessageView;
use pulse_core::{EmailAddress, Mailbox};

use crate::view::blocked::fill_offers;
use crate::view::timeline::TimelineItem;

/// The author above a bubble. No `Debug`: it is an address.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthorView {
    /// The name they gave, if any.
    pub name: Option<String>,
    /// Their address, always shown: a name can be made up.
    pub address: String,
}

impl From<&Mailbox> for AuthorView {
    fn from(from: &Mailbox) -> Self {
        Self {
            name: from.name.clone(),
            address: from.address.to_string(),
        }
    }
}

/// Puts the authors of `messages` on their bubbles in `items`: on each
/// incoming one that does not follow another of the same person. The menu of
/// each offers to block its sender, or to unblock one of the `blocked`.
pub fn fill(items: &mut [TimelineItem], messages: &[MessageView], blocked: &[EmailAddress]) {
    fill_offers(items, messages, blocked);
    let mut above = None;
    for item in items {
        let TimelineItem::Message(bubble) = item else {
            // A day or *New* between two messages starts over.
            above = None;
            continue;
        };
        let from = messages
            .iter()
            .map(|view| &view.message)
            .find(|message| message.id == bubble.id)
            .filter(|message| message.direction == Direction::Incoming)
            .map(|message| &message.from);
        let address = from.map(|from| &from.address);
        if address != above {
            bubble.author = from.map(AuthorView::from);
        }
        above = address;
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;
    use pulse_core::Timestamp;

    use super::*;
    use crate::i18n::EN;
    use crate::view::test_support::message;
    use crate::view::timeline::build;

    const DAY: i64 = 86_400_000;

    /// An incoming message `id`, at `at`, from `name` at `address`.
    fn from(id: &str, at: i64, address: &str, name: Option<&str>) -> MessageView {
        let mut view = message(id, Timestamp::from_millis(at), false);
        let address = EmailAddress::parse(address).unwrap();
        view.message.from = Mailbox::new(address, name.map(str::to_owned));
        view
    }

    /// Two people of a thread may share a name, and one may use the
    /// other's (audit 2026-12-23, item 3).
    #[test]
    fn a_thread_says_who_wrote_what() {
        let messages = [
            from("1@x.example", 0, "anna@pulse.example", Some("Anna")),
            from("2@x.example", 1_000, "anna@pulse.example", Some("Anna")),
            from("3@x.example", 2_000, "anna@other.example", Some("Anna")),
            message("4@x.example", Timestamp::from_millis(3_000), true),
            from("5@x.example", 4_000, "anna@other.example", None),
            from("6@x.example", DAY, "anna@other.example", None),
        ];
        let now = Timestamp::from_millis(2 * DAY);
        let mut items = build(&messages, None, now, &TimeZone::UTC, &EN);
        let blocked = [EmailAddress::parse("anna@other.example").unwrap()];
        fill(&mut items, &messages, &blocked);
        let offers: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message(bubble) => Some(bubble.block.as_ref()),
                _ => None,
            })
            .map(|offer| offer.map(|offer| offer.blocked))
            .collect();
        let (offered, taken) = (Some(false), Some(true));
        assert_eq!(offers, [offered, offered, taken, None, taken, taken]);
        let shown: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Message(bubble) => Some(bubble.author.as_ref()),
                _ => None,
            })
            .map(|author| author.map(|a| (a.name.as_deref(), a.address.as_str())))
            .collect();
        assert_eq!(
            shown,
            [
                Some((Some("Anna"), "anna@pulse.example")),
                None,
                Some((Some("Anna"), "anna@other.example")),
                None,
                Some((None, "anna@other.example")),
                Some((None, "anna@other.example")),
            ]
        );
    }
}
