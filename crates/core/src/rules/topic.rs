//! What a mail is about: its subject without what mail programs put around
//! it. A chat shows it where it changes. It never decides where a message
//! belongs (ADR 0003).

use crate::address::is_hidden;

use super::reply::{FORWARD_PREFIXES, REPLY_PREFIXES, opening_subject};

/// The most characters a [`topic`] has: a header may be far longer.
const TOPIC_CHARS: usize = 200;

/// What `subject` says, on one line and without `Re:`, `Fwd:` and the like,
/// nor characters nobody sees. `None` if that is nothing, or only ASCII
/// punctuation and dots: encrypted mail has `...` or `[...]` for a subject.
#[must_use]
pub fn topic(subject: &str) -> Option<String> {
    let seen = |c: &char| c.is_whitespace() || !(is_hidden(*c) || has_no_width(*c));
    let seen: String = subject.chars().filter(seen).collect();
    let line = seen.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = line.as_str();
    while let Some(bare) = without_prefix(rest) {
        rest = bare;
    }
    let says = |c: char| !(c.is_ascii_punctuation() || c.is_whitespace() || c == '…');
    rest.contains(says)
        .then(|| rest.trim_start().chars().take(TOPIC_CHARS).collect())
}

/// Soft hyphen, zero-width space, word joiner and byte order mark. Not the
/// zero-width joiner: emoji are put together with it.
pub(super) const fn has_no_width(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{200B}' | '\u{2060}' | '\u{FEFF}')
}

/// Whether two [`topic`]s are one: programs change the case of a subject.
#[must_use]
pub fn same_topic(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// Whether the first line of `text` is `subject`, a [`topic`]. Also if the
/// subject is only the beginning of the line: Pulse gives the first message
/// of a chat such a one ([`opening_subject`]).
#[must_use]
pub fn opens_with_topic(text: &str, subject: &str) -> bool {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let whole = line.and_then(topic);
    let cut = opening_subject(text).and_then(|line| topic(&line));
    [whole, cut]
        .iter()
        .flatten()
        .any(|opening| same_topic(opening, subject))
}

/// `subject` after its first prefix; `None` if it starts with none.
fn without_prefix(subject: &str) -> Option<&str> {
    let (head, rest) = subject.split_once(':')?;
    let head = without_count(head.trim()).to_lowercase();
    let known = REPLY_PREFIXES.iter().chain(FORWARD_PREFIXES);
    known
        .into_iter()
        .any(|prefix| head == *prefix)
        .then_some(rest)
}

/// `Re` of `Re[2]` or `Re(2)`: some programs count the answers.
fn without_count(head: &str) -> &str {
    let count = head.strip_suffix([']', ')']);
    let count = count.map(|head| head.trim_end_matches(|c: char| c.is_ascii_digit()));
    count
        .and_then(|head| head.strip_suffix(['[', '(']))
        .map_or(head, str::trim_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_has_no_prefixes() {
        for subject in [
            "Budget",
            " Re: Budget ",
            "RE: Fwd: re : Budget",
            "Re[2]: Budget",
            "AW (3): Budget",
            "Ответ: Budget",
        ] {
            assert_eq!(topic(subject).as_deref(), Some("Budget"), "{subject}");
        }
    }

    #[test]
    fn what_is_not_a_prefix_stays() {
        for subject in ["Reports: Q3", "WG2: agenda", "Flat [2]: keys", "🎉"] {
            assert_eq!(topic(subject).as_deref(), Some(subject));
        }
        assert_eq!(
            topic("Price\r\n\t list").as_deref(),
            Some("Price list"),
            "one line"
        );
    }

    #[test]
    fn a_subject_that_says_nothing_is_no_topic() {
        for subject in [
            "",
            "  ",
            "Re:",
            "Fwd: Re: ",
            "...",
            "…",
            "Re: [...]",
            "\u{200B}",
        ] {
            assert_eq!(topic(subject), None, "{subject}");
        }
    }

    #[test]
    fn what_nobody_sees_is_left_out() {
        assert_eq!(
            topic("Re: Invoice \u{202E}fdp.exe\u{200E}\u{FEFF}").as_deref(),
            Some("Invoice fdp.exe")
        );
        let family = "👩\u{200D}👧";
        assert_eq!(topic(family).as_deref(), Some(family), "one emoji");
    }

    #[test]
    fn a_topic_has_an_end() {
        let topic = topic(&"Ж".repeat(100_000)).unwrap();
        assert_eq!(topic.chars().count(), TOPIC_CHARS);
    }

    #[test]
    fn the_case_does_not_matter() {
        assert!(same_topic("Счёт за декабрь", "СЧЁТ ЗА ДЕКАБРЬ"));
        assert!(!same_topic("Budget", "Budget 2027"));
    }

    #[test]
    fn a_text_that_opens_with_its_topic_is_recognised() {
        let long = "One two three ".repeat(20);
        for text in ["Lunch on Friday?\nAt one", &long] {
            let subject = opening_subject(text).unwrap();
            assert!(opens_with_topic(text, &topic(&subject).unwrap()), "{text}");
        }
        let whole = topic(&long).unwrap();
        assert!(opens_with_topic(&long, &whole), "not cut");
        assert!(!opens_with_topic("Lunch on Friday?", "Lunch"));
        assert!(!opens_with_topic("", "Lunch"));
    }
}
