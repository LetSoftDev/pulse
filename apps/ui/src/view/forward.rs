//! A forwarded message as a card inside its bubble (P12 Forwarded, plan
//! U43). The core finds the forward (`pulse_core::rules::split_forward`);
//! this maps it to what the card shows.

use std::fmt;

use jiff::fmt::rfc2822;
use jiff::tz::TimeZone;
use pulse_core::Timestamp;
use pulse_core::rules::{Forward, split_forward};

use crate::i18n::Strings;
use crate::view::chat_rows::initial;
use crate::view::format::list_time;

/// The card of a forwarded message. `Debug` hides every field: they are
/// mail text and names.
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardView {
    /// Who wrote it: the name of its sender, or the address.
    pub author: String,
    /// The author's initial, for the small avatar.
    pub initial: String,
    /// When it was written: short, as in the chat list, if its date line
    /// can be read, else the line as it is; empty without one.
    pub date: String,
    /// The forwarded text; untrusted, shown as text.
    pub text: String,
}

impl fmt::Debug for ForwardView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ForwardView").finish_non_exhaustive()
    }
}

/// `text` as the bubble shows it: what the sender typed and, when it
/// holds an inline forward, its card.
#[must_use]
pub fn split(
    text: &str,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> (String, Option<ForwardView>) {
    match split_forward(text) {
        Some(forward) => {
            let card = card(&forward, now, tz, s);
            (forward.typed, Some(card))
        }
        None => (text.to_owned(), None),
    }
}

fn card(forward: &Forward, now: Timestamp, tz: &TimeZone, s: &Strings) -> ForwardView {
    let author = forward
        .author
        .clone()
        .unwrap_or_else(|| s.unknown_sender.to_owned());
    ForwardView {
        initial: initial(&author),
        author,
        date: forward
            .date
            .as_deref()
            .map_or_else(String::new, |line| short_date(line, now, tz, s)),
        text: forward.text.clone(),
    }
}

/// The date line of a forward. Mail apps write it in their own language
/// and order, so only the mail format (RFC 2822, what Pulse and Gmail's
/// exports write) is read; anything else is shown as written.
fn short_date(line: &str, now: Timestamp, tz: &TimeZone, s: &Strings) -> String {
    rfc2822::parse(line.trim()).map_or_else(
        |_| line.to_owned(),
        |at| {
            let at = Timestamp::from_millis(at.timestamp().as_millisecond());
            list_time(at, now, tz, s)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{EN, RU};

    const FORWARD: &str = "Here's what he wrote\n\n\
        ---------- Forwarded message ---------\n\
        From: Karol Example <karol@pulse.example>\n\
        Date: Wed, 16 Dec 2026 14:18:00 +0000\n\
        Subject: Keys\n\
        To: anna@pulse.example\n\
        \n\
        Friday at 10 is fine.";

    /// 16 December 2026, 20:00 UTC: the day of `FORWARD`.
    fn now() -> Timestamp {
        Timestamp::from_millis(1_797_451_200_000)
    }

    /// Dates no parser can be sure of stay as the sender's app wrote them.
    #[test]
    fn a_date_in_another_format_is_shown_as_written() {
        for line in ["16 December 2026 at 09:12:40 GMT+1", "среда, 16 дек. 2026"] {
            assert_eq!(short_date(line, now(), &TimeZone::UTC, &EN), line);
        }
        let earlier = "Mon, 14 Dec 2026 23:30:00 -0200";
        assert_eq!(short_date(earlier, now(), &TimeZone::UTC, &EN), "Tue");
    }

    #[test]
    fn a_forward_becomes_a_card_under_the_typed_text() {
        let (typed, card) = split(FORWARD, now(), &TimeZone::UTC, &EN);
        assert_eq!(typed, "Here's what he wrote");
        let card = card.unwrap_or_else(|| panic!("no card"));
        assert_eq!(card.author, "Karol Example");
        assert_eq!(card.initial, "K");
        assert_eq!(card.date, "14:18");
        assert_eq!(card.text, "Friday at 10 is fine.");
    }

    #[test]
    fn text_without_a_forward_stays_as_it_is() {
        assert_eq!(
            split("Lunch?", now(), &TimeZone::UTC, &EN),
            ("Lunch?".to_owned(), None)
        );
    }

    #[test]
    fn a_forward_with_a_missing_from_line_uses_unknown_sender() {
        let text = "---------- Forwarded message ---------\nDate: Wed\n\nSee you";
        let card = split(text, now(), &TimeZone::UTC, &RU)
            .1
            .unwrap_or_else(|| panic!("no card"));
        assert_eq!(card.author, RU.unknown_sender);
        assert_eq!(card.initial, initial(RU.unknown_sender));
        assert_eq!(card.text, "See you");
    }

    #[test]
    fn debug_hides_the_card() {
        let card = split(FORWARD, now(), &TimeZone::UTC, &EN)
            .1
            .unwrap_or_else(|| panic!("no card"));
        let debug = format!("{card:?}");
        for hidden in ["Karol", "Friday", "Wed"] {
            assert!(!debug.contains(hidden), "{debug}");
        }
    }
}
