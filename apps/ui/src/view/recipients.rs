//! Whom the composer's message goes to, before it is sent.

use pulse_core::Mailbox;
use pulse_core::model::PeopleBook;
use pulse_core::rules::Recipients;

use crate::i18n::Strings;

/// How many names the line shows before "and 3 more".
const NAMES: usize = 3;

/// The recipients above the composer. No `Debug`: they are addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct RecipientsView {
    /// "To: Anna, Ben and 2 more".
    pub summary: String,
    /// Everyone with their address, one line each; hidden copies say so.
    pub people: Vec<String>,
}

/// The recipients of a message in a thread, or in a chat when others get a
/// hidden copy; `None` in a plain chat, whose header names the one person.
/// The `book` names them, on the screen only.
#[must_use]
pub fn recipients_view(
    recipients: &Recipients,
    book: &PeopleBook,
    thread: bool,
    s: &Strings,
) -> Option<RecipientsView> {
    if !thread && recipients.bcc.is_empty() {
        return None;
    }
    let seen: Vec<&Mailbox> = recipients.to.iter().chain(&recipients.cc).collect();
    let all: Vec<&Mailbox> = seen.iter().copied().chain(&recipients.bcc).collect();
    let names: Vec<&str> = all
        .iter()
        .take(NAMES)
        .map(|m| book.display_name(m))
        .collect();
    let more = u32::try_from(all.len().saturating_sub(NAMES)).unwrap_or(u32::MAX);
    let hidden = recipients
        .bcc
        .iter()
        .map(|m| (s.hidden_copy)(&full(m, book)));
    Some(RecipientsView {
        summary: (s.message_goes_to)(&names.join(", "), more),
        people: seen.iter().map(|m| full(m, book)).chain(hidden).collect(),
    })
}

/// "Anna, anna@pulse.example".
fn full(mailbox: &Mailbox, book: &PeopleBook) -> String {
    match book.name(&mailbox.address).or(mailbox.name.as_deref()) {
        Some(name) => format!("{name}, {}", mailbox.address),
        None => mailbox.address.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::mailbox;

    use super::*;
    use crate::i18n::{EN, RU};

    fn people(to: usize, bcc: usize) -> Recipients {
        let some = |kind: &str, count| {
            (1..=count)
                .map(|n| mailbox(&format!("{kind}{n}@pulse.example"), None))
                .collect()
        };
        Recipients {
            to: vec![mailbox("anna@pulse.example", Some("Anna"))],
            cc: some("cc", to - 1),
            bcc: some("bcc", bcc),
        }
    }

    /// An answer in a thread goes to everyone in it: the user must see that
    /// before *Send* (audit 2026-12-23, item 3).
    #[test]
    fn a_thread_names_everyone_who_gets_the_answer() {
        let shown = recipients_view(&people(2, 0), &PeopleBook::default(), true, &EN).unwrap();
        assert_eq!(shown.summary, "To: Anna, cc1@pulse.example");
        assert_eq!(
            shown.people,
            ["Anna, anna@pulse.example", "cc1@pulse.example"]
        );
        let shown = recipients_view(&people(5, 0), &PeopleBook::default(), true, &RU).unwrap();
        assert_eq!(
            shown.summary,
            "Кому: Anna, cc1@pulse.example, cc2@pulse.example и ещё 2"
        );
        assert_eq!(shown.people.len(), 5);
    }

    #[test]
    fn a_chat_shows_recipients_only_for_hidden_copies() {
        assert!(recipients_view(&people(1, 0), &PeopleBook::default(), false, &EN).is_none());
        let shown = recipients_view(&people(1, 1), &PeopleBook::default(), false, &EN).unwrap();
        assert_eq!(shown.people[1], "bcc1@pulse.example (hidden copy)");
    }
}
