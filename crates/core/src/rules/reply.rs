//! Rules for replies and forwards: threading headers, subject prefixes and
//! new Message-IDs (RFC 5322 §3.6.4).

use uuid::Uuid;

use crate::EmailAddress;

/// How many Message-IDs a reply's `References` keeps. Long threads would
/// otherwise grow the header without bound; the first id (the thread root)
/// and the most recent ones are what threading needs.
pub const MAX_REFERENCES: usize = 20;

/// `References` for a reply: the parent's references, then the parent's
/// own id, without duplicates. Over [`MAX_REFERENCES`], the root and the
/// newest ids are kept.
///
/// `parent_id` is `None` when the parent has no Message-ID of its own (only
/// a local [fallback id](crate::rules::is_fallback_message_id), which must
/// not be sent): the chain then ends with the parent's references.
#[must_use]
pub fn reply_references(parent_references: &[String], parent_id: Option<&str>) -> Vec<String> {
    let mut references: Vec<String> = Vec::with_capacity(parent_references.len() + 1);
    for id in parent_references
        .iter()
        .map(String::as_str)
        .chain(parent_id)
    {
        if !references.iter().any(|known| known == id) {
            references.push(id.to_owned());
        }
    }
    if references.len() > MAX_REFERENCES {
        let newest = references.split_off(references.len() - (MAX_REFERENCES - 1));
        references.truncate(1);
        references.extend(newest);
    }
    references
}

/// Prefixes that already mark a reply, in the languages Pulse ships and
/// the ones common in its users' mail (German `AW`, Nordic `SV`, Dutch
/// `Antw`, Russian `Ответ`/`Отв`).
pub(super) const REPLY_PREFIXES: &[&str] = &["re", "aw", "sv", "antw", "ответ", "отв"];

/// Prefixes that already mark a forward (`WG` German, `Пересл` Russian).
pub(super) const FORWARD_PREFIXES: &[&str] = &["fwd", "fw", "wg", "пересл"];

/// The subject of a reply: `Re: ` before the original, unless it already
/// carries a reply prefix, so threads do not grow `Re: Re: Re:`.
#[must_use]
pub fn reply_subject(original: Option<&str>) -> String {
    with_prefix("Re", REPLY_PREFIXES, original)
}

/// The subject of a forward: `Fwd: ` before the original, unless it
/// already carries a forward prefix.
#[must_use]
pub fn forward_subject(original: Option<&str>) -> String {
    with_prefix("Fwd", FORWARD_PREFIXES, original)
}

/// The most characters [`opening_subject`] takes.
const OPENING_SUBJECT_CHARS: usize = 60;

/// The subject of a chat's first message, from its text: people read chats
/// without subjects, but a mail without one looks like spam to the peer's
/// program. The first line that is not blank, cut between words; `None` if
/// there is none.
#[must_use]
pub fn opening_subject(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    if line.chars().count() <= OPENING_SUBJECT_CHARS {
        return Some(line.to_owned());
    }
    let cut: String = line.chars().take(OPENING_SUBJECT_CHARS).collect();
    let whole = cut
        .rsplit_once(char::is_whitespace)
        .map_or(cut.as_str(), |(words, _)| words);
    Some(format!("{}…", whole.trim_end()))
}

/// Whether `subject` starts with one of `prefixes` and a colon (case
/// ignored, optional spaces before the colon).
#[must_use]
pub fn has_subject_prefix(subject: &str, prefixes: &[&str]) -> bool {
    let Some((head, _)) = subject.trim_start().split_once(':') else {
        return false;
    };
    let head = head.trim_end().to_lowercase();
    prefixes.iter().any(|prefix| head == *prefix)
}

/// Whether the subject says the message is a forward; quote detection
/// leaves forwarded text in the body.
#[must_use]
pub fn is_forward_subject(subject: &str) -> bool {
    has_subject_prefix(subject, FORWARD_PREFIXES)
}

fn with_prefix(prefix: &str, known: &[&str], original: Option<&str>) -> String {
    let original = original.unwrap_or_default().trim();
    if has_subject_prefix(original, known) {
        original.to_owned()
    } else if original.is_empty() {
        format!("{prefix}:")
    } else {
        format!("{prefix}: {original}")
    }
}

/// A fresh Message-ID (without angle brackets) in the sender's domain, so
/// it is globally unique and does not reveal the device. Random (UUID v4),
/// never derived from content or time.
#[must_use]
pub fn new_message_id(sender: &EmailAddress) -> String {
    format!("{}@{}", Uuid::new_v4().simple(), sender.domain())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures::addr;

    fn ids(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|i| format!("{i}@pulse.example")).collect()
    }

    #[test]
    fn references_append_the_parent_once() {
        let parent = ["a@pulse.example".to_owned(), "b@pulse.example".to_owned()];
        assert_eq!(
            reply_references(&parent, Some("c@pulse.example")),
            ["a@pulse.example", "b@pulse.example", "c@pulse.example"]
        );
        assert_eq!(
            reply_references(&parent, Some("b@pulse.example")),
            ["a@pulse.example", "b@pulse.example"]
        );
        assert_eq!(
            reply_references(&[], Some("c@pulse.example")),
            ["c@pulse.example"]
        );
        assert_eq!(reply_references(&parent, None), parent);
    }

    #[test]
    fn long_references_keep_the_root_and_the_newest() {
        let references = reply_references(&ids(0..30), Some("30@pulse.example"));
        assert_eq!(references.len(), MAX_REFERENCES);
        assert_eq!(references[0], "0@pulse.example");
        assert_eq!(references[1], "12@pulse.example");
        assert_eq!(references[MAX_REFERENCES - 1], "30@pulse.example");
    }

    #[test]
    fn subjects_get_one_prefix() {
        assert_eq!(reply_subject(Some("Budget")), "Re: Budget");
        assert_eq!(reply_subject(Some("RE: Budget")), "RE: Budget");
        assert_eq!(reply_subject(Some("Aw : Budget")), "Aw : Budget");
        assert_eq!(reply_subject(Some("Ответ: Бюджет")), "Ответ: Бюджет");
        assert_eq!(reply_subject(Some("Fwd: Budget")), "Re: Fwd: Budget");
        assert_eq!(reply_subject(None), "Re:");
        assert_eq!(reply_subject(Some("Reports: Q3")), "Re: Reports: Q3");
        assert_eq!(forward_subject(Some("Budget")), "Fwd: Budget");
        assert_eq!(forward_subject(Some("FW: Budget")), "FW: Budget");
        assert_eq!(forward_subject(Some("Re: Budget")), "Fwd: Re: Budget");
        assert!(is_forward_subject("Пересл: Отчёт"));
        assert!(!is_forward_subject("Forward planning"));
    }

    #[test]
    fn a_first_message_gets_its_subject_from_its_text() {
        assert_eq!(
            opening_subject(" \n Hi Anna! \nMore"),
            Some("Hi Anna!".into())
        );
        assert_eq!(opening_subject(" \n"), None);
        let long = "Привет ".repeat(20);
        let subject = opening_subject(&long).unwrap();
        assert!(subject.ends_with("Привет…"), "{subject}");
        assert!(subject.chars().count() <= OPENING_SUBJECT_CHARS + 1);
        let one_word = opening_subject(&"x".repeat(200)).unwrap();
        assert_eq!(one_word.chars().count(), OPENING_SUBJECT_CHARS + 1);
    }

    #[test]
    fn new_ids_are_unique_and_in_the_sender_domain() {
        let sender = addr("me@pulse.example");
        let (first, second) = (new_message_id(&sender), new_message_id(&sender));
        assert_ne!(first, second);
        assert!(first.ends_with("@pulse.example"), "{first}");
        assert!(!first.contains('<') && !first.contains("me@"), "{first}");
    }
}
