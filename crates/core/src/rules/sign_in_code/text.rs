//! A mail cut into statements and words.

use super::words::{
    CODE, CONFIRM, IN, NOBODY, NOT, ONCE, ONCE_PAIRS, SHARE, SIGN, SIGN_IN, SOMETHING_ELSE,
};
use crate::rules::topic::has_no_width;

/// How much of a mail is read: one with a code is short and has it at the
/// top.
const READ_CHARS: usize = 3000;

/// A sentence, or a line without one: what stands together.
pub(super) struct Statement {
    pub(super) words: Vec<Word>,
    /// Whether a line begins with it.
    pub(super) begins_line: bool,
}

/// The statements of `text`, without quoted lines.
pub(super) fn statements(text: &str) -> Vec<Statement> {
    let end = text.char_indices().nth(READ_CHARS).map(|(at, _)| at);
    let mut statements = Vec::new();
    for line in text[..end.unwrap_or(text.len())].lines() {
        if !line.trim_start().starts_with(['>', '|']) {
            split(&seen(line), &mut statements);
        }
    }
    if end.is_some() {
        // Half a number would look like a whole one.
        statements.pop();
    }
    statements
}

/// `line` without characters nobody sees and with one kind of dash.
fn seen(line: &str) -> String {
    let dash = |c| matches!(c, '\u{2010}'..='\u{2015}' | '\u{2212}');
    let line = line.chars().filter(|c| !has_no_width(*c));
    line.map(|c| if dash(c) { '-' } else { c }).collect()
}

fn split(line: &str, statements: &mut Vec<Statement>) {
    let mut words = Vec::new();
    let mut begins_line = true;
    for word in line.split_whitespace().flat_map(apart) {
        let ends = word.ends_with(&['.', '!', '?']);
        words.push(word);
        if ends {
            statements.push(Statement {
                words: std::mem::take(&mut words),
                begins_line,
            });
            begins_line = false;
        }
    }
    if !words.is_empty() {
        statements.push(Statement { words, begins_line });
    }
}

/// `word`, or the parts of one like `code:482913`, `code=482913` and
/// `-482913`.
fn apart(word: &str) -> Vec<Word> {
    if let Some(rest) = word.strip_prefix('-').filter(|rest| !rest.is_empty()) {
        return vec![Word::new("-"), Word::new(rest)];
    }
    let label = |head: &str| {
        let head = Word::new(head);
        head.is(CODE) || head.begins(SIGN_IN) || head.begins(CONFIRM)
    };
    match word.find([':', '=']) {
        Some(at) if at + 1 < word.len() && label(&word[..at]) => {
            vec![Word::new(&word[..=at]), Word::new(&word[at + 1..])]
        }
        _ => vec![Word::new(word)],
    }
}

/// What may surround a word: quotes, brackets, Markdown, arrows.
fn is_around(c: char) -> bool {
    !c.is_alphanumeric()
        && !matches!(
            c,
            '-' | '+'
                | '#'
                | '№'
                | '%'
                | '$'
                | '€'
                | '£'
                | '₽'
                | '₴'
                | '₸'
                | '₹'
                | '&'
                | '@'
                | '/'
        )
}

pub(super) struct Word {
    /// As it stands in the text.
    whole: String,
    /// Without the punctuation around it. Empty if it has nothing else.
    pub(super) bare: String,
    lower: String,
}

impl Word {
    fn new(whole: &str) -> Self {
        // A masked number is none: `**4821` of a card.
        let bare = whole.trim_matches(is_around);
        Self {
            whole: whole.to_owned(),
            bare: bare.to_owned(),
            lower: bare.to_lowercase(),
        }
    }

    /// Whether it is one of `words`.
    pub(super) fn is(&self, words: &[&str]) -> bool {
        words.contains(&self.lower.as_str())
    }

    /// Whether it begins like one of `words`.
    pub(super) fn begins(&self, words: &[&str]) -> bool {
        words.iter().any(|start| self.lower.starts_with(start))
    }

    /// Whether it is one of `words` or a form of one. In Russian that is how
    /// it begins; in English *sale* must not be found in *Salesforge*.
    pub(super) fn is_one_of(&self, words: &[&str]) -> bool {
        if self.is_cyrillic() {
            return self.begins(words);
        }
        self.is(words)
            || ["'s", "’s", "s"].iter().any(|end| {
                self.lower
                    .strip_suffix(end)
                    .is_some_and(|word| words.contains(&word))
            })
    }

    pub(super) fn is_number(&self) -> bool {
        !self.bare.is_empty() && self.bare.chars().all(|c| c.is_ascii_digit())
    }

    /// Whether the text goes on right after it, without punctuation.
    pub(super) fn runs_on(&self) -> bool {
        self.whole.ends_with(&self.bare)
    }

    /// Whether one of `signs` is among the punctuation after it.
    pub(super) fn ends_with(&self, signs: &[char]) -> bool {
        let after = self.whole.trim_end_matches(is_around).len();
        self.whole[after..].contains(signs)
    }

    /// Whether it leads to what follows: *is*, a dash, a colon.
    pub(super) fn leads_on(&self) -> bool {
        self.is(&["is", "-"]) || self.ends_with(&[':', '='])
    }

    pub(super) fn is_capitalised(&self) -> bool {
        self.bare.chars().next().is_some_and(char::is_uppercase)
    }

    pub(super) fn is_cyrillic(&self) -> bool {
        self.lower
            .chars()
            .any(|c| matches!(c, '\u{0400}'..='\u{04FF}'))
    }

    /// Whether a code of letters and digits may be meant: `X7K-29Q`, not
    /// *6-digit*.
    pub(super) fn is_mixed(&self) -> bool {
        self.digits() > 0
            && self.bare.contains(char::is_uppercase)
            && !self.bare.contains(char::is_lowercase)
            && self.bare.chars().count() >= 5
    }

    pub(super) fn digits(&self) -> usize {
        self.bare.chars().filter(char::is_ascii_digit).count()
    }
}

impl Statement {
    /// Whether two words of it that follow each other are like this.
    fn has_pair(&self, like: impl Fn(&Word, &Word) -> bool) -> bool {
        self.words.windows(2).any(|pair| like(&pair[0], &pair[1]))
    }

    pub(super) fn is_about_signing_in(&self) -> bool {
        self.words.iter().any(|word| word.begins(SIGN_IN))
            || self.words.iter().any(|word| word.is(NOBODY))
            || self.has_pair(|one, other| one.is(SIGN) && other.is(IN))
            || self.has_pair(|one, other| one.is(NOT) && other.is(SHARE))
            || self.is_about_once()
    }

    pub(super) fn is_about_confirming(&self) -> bool {
        self.words.iter().any(|word| word.begins(CONFIRM))
    }

    pub(super) fn is_about_once(&self) -> bool {
        self.words.iter().any(|word| word.begins(ONCE))
            || self.has_pair(|one, other| {
                let pairs = ONCE_PAIRS.iter();
                pairs
                    .into_iter()
                    .any(|(a, b)| one.is(&[a]) && other.is(&[b]))
            })
    }

    /// Whether it speaks of an order, a discount or the like.
    pub(super) fn is_something_else(&self) -> bool {
        let words = self.words.iter().enumerate();
        // *In order to sign in* is about no order.
        let in_order = |at: usize| at > 0 && self.words[at - 1].is(&["in"]);
        words.into_iter().any(|(at, word)| {
            word.bare.contains('%')
                || (word.is_one_of(SOMETHING_ELSE) && !(word.is(&["order"]) && in_order(at)))
        })
    }

    pub(super) fn ends_with(&self, signs: &[char]) -> bool {
        self.words.last().is_some_and(|word| word.ends_with(signs))
    }
}
