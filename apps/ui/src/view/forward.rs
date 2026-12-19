//! A forwarded message as a card inside its bubble (P12 Forwarded, plan
//! U43). The core finds the forward (`pulse_core::rules::split_forward`);
//! this maps it to what the card shows.

use std::fmt;

use pulse_core::rules::{Forward, split_forward};

use crate::i18n::Strings;
use crate::view::chat_rows::initial;

/// The card of a forwarded message. `Debug` hides every field: they are
/// mail text and names.
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardView {
    /// Who wrote it: the name of its sender, or the address.
    pub author: String,
    /// The author's initial, for the small avatar.
    pub initial: String,
    /// Its date as the forward wrote it; empty when it had none.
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
pub fn split(text: &str, s: &Strings) -> (String, Option<ForwardView>) {
    match split_forward(text) {
        Some(forward) => {
            let card = card(&forward, s);
            (forward.typed, Some(card))
        }
        None => (text.to_owned(), None),
    }
}

fn card(forward: &Forward, s: &Strings) -> ForwardView {
    let author = forward
        .author
        .clone()
        .unwrap_or_else(|| s.unknown_sender.to_owned());
    ForwardView {
        initial: initial(&author),
        author,
        date: forward.date.clone().unwrap_or_default(),
        text: forward.text.clone(),
    }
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

    #[test]
    fn a_forward_becomes_a_card_under_the_typed_text() {
        let (typed, card) = split(FORWARD, &EN);
        assert_eq!(typed, "Here's what he wrote");
        let card = card.unwrap_or_else(|| panic!("no card"));
        assert_eq!(card.author, "Karol Example");
        assert_eq!(card.initial, "K");
        assert_eq!(card.date, "Wed, 16 Dec 2026 14:18:00 +0000");
        assert_eq!(card.text, "Friday at 10 is fine.");
    }

    #[test]
    fn text_without_a_forward_stays_as_it_is() {
        assert_eq!(split("Lunch?", &EN), ("Lunch?".to_owned(), None));
    }

    #[test]
    fn a_forward_with_a_missing_from_line_uses_unknown_sender() {
        let text = "---------- Forwarded message ---------\nDate: Wed\n\nSee you";
        let card = split(text, &RU).1.unwrap_or_else(|| panic!("no card"));
        assert_eq!(card.author, RU.unknown_sender);
        assert_eq!(card.initial, initial(RU.unknown_sender));
        assert_eq!(card.text, "See you");
    }

    #[test]
    fn debug_hides_the_card() {
        let card = split(FORWARD, &EN).1.unwrap_or_else(|| panic!("no card"));
        let debug = format!("{card:?}");
        for hidden in ["Karol", "Friday", "Wed"] {
            assert!(!debug.contains(hidden), "{debug}");
        }
    }
}
