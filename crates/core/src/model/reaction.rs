//! Emoji put on somebody's message (ADR 0038). By mail such a reaction is a
//! message of its own, which names the one it is about in `In-Reply-To`.

use std::fmt;

use crate::rules::is_emoji;

/// The emoji of a reaction: at least one, each once.
///
/// `Debug` shows how many: what people feel about a message is as private as
/// the message.
#[derive(Clone, PartialEq, Eq)]
pub struct Reaction(Vec<String>);

impl Reaction {
    /// The most emoji one person puts on a message; more are not shown.
    pub const MAX: usize = 20;

    /// The reaction written as `text`: emoji with white space between them.
    /// `None` if there is anything else in it, so that no words get lost.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut emoji: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            if !is_emoji(word) {
                return None;
            }
            let is_new = !emoji.iter().any(|known| known == word);
            if is_new && emoji.len() < Self::MAX {
                emoji.push(word.to_owned());
            }
        }
        (!emoji.is_empty()).then_some(Self(emoji))
    }

    /// Its emoji, in the order written.
    pub fn emoji(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    /// What [`Self::parse`] reads: the form it is stored and sent in.
    #[must_use]
    pub fn text(&self) -> String {
        self.0.join(" ")
    }
}

impl fmt::Debug for Reaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Reaction({})", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_emoji_and_nothing_else() {
        let reaction = Reaction::parse(" 👍 🎉\t👍\r\n").unwrap();
        assert_eq!(reaction.emoji().collect::<Vec<_>>(), ["👍", "🎉"]);
        assert_eq!(reaction.text(), "👍 🎉");
        assert_eq!(Reaction::parse(&reaction.text()), Some(reaction));
        for text in ["", " \n", "ok", "👍 ok", "👍👍"] {
            assert_eq!(Reaction::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn there_is_an_end_to_it() {
        let many: Vec<String> = ('\u{1F600}'..='\u{1F640}').map(String::from).collect();
        let reaction = Reaction::parse(&many.join(" ")).unwrap();
        assert_eq!(reaction.emoji().count(), Reaction::MAX);
    }

    #[test]
    fn debug_hides_the_emoji() {
        let debug = format!("{:?}", Reaction::parse("👍 🎉").unwrap());
        assert_eq!(debug, "Reaction(2)");
    }
}
