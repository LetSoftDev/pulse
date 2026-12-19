//! How an inline forward is recognized in a message's text. Shared by
//! `pulse-mime` (a forward is never split as a quote) and the client
//! (a forward is shown as a card).

use std::fmt;

/// The line that starts an inline forward, lowercase and without the
/// dashes around it: Gmail, Thunderbird and Apple Mail, in English,
/// Russian, German and French, and Yandex.
pub const FORWARD_MARKERS: &[&str] = &[
    "forwarded message",
    "begin forwarded message:",
    "пересланное сообщение",
    "пересылаемое сообщение",
    "начало переадресованного сообщения:",
    "weitergeleitete nachricht",
    "message transféré",
];

/// Header names of the forwarded message's author, English and Russian.
const FROM_NAMES: &[&str] = &["from", "от"];
/// Header names of its date, English and Russian.
const DATE_NAMES: &[&str] = &["date", "дата"];
/// Every header name a forward's header block may hold, lowercase,
/// English and Russian (Outlook writes `Sent`/`Отправлено`). Only these
/// make a line a header: a forwarded text that starts with
/// `https://…` or `Note: …` keeps that line.
const HEADER_NAMES: &[&str] = &[
    "from",
    "date",
    "subject",
    "to",
    "cc",
    "sent",
    "от",
    "дата",
    "тема",
    "кому",
    "копия",
    "отправлено",
];

/// An inline forward found in a message's text. `Debug` hides every
/// field: they are mail text and names.
#[derive(Clone, PartialEq, Eq)]
pub struct Forward {
    /// What the sender typed above the forward; empty when nothing.
    pub typed: String,
    /// Who wrote the forwarded message: the name of its `From:` line, or
    /// the address when it has no name; `None` without a `From:` line.
    pub author: Option<String>,
    /// Its `Date:` line as written; `None` without one.
    pub date: Option<String>,
    /// The forwarded text.
    pub text: String,
}

impl fmt::Debug for Forward {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Forward")
            .field("has_author", &self.author.is_some())
            .finish_non_exhaustive()
    }
}

/// Whether `line` starts an inline forward: one of [`FORWARD_MARKERS`],
/// with any dashes and spaces around it, in any case.
#[must_use]
pub fn is_forward_marker(line: &str) -> bool {
    let marker = line.trim().trim_matches('-').trim().to_lowercase();
    FORWARD_MARKERS.contains(&marker.as_str())
}

/// The first inline forward in `text`, split into what was typed above
/// it, its header lines and its text; `None` when `text` has none. The
/// header lines (`From:`, `Date:`, `Subject:`, `To:`, `Cc:`, `Sent:`, in
/// English or Russian, any case, in any order) run to the first line that
/// is not one of them. The
/// parts stay plain text: nothing here is markup.
#[must_use]
pub fn split_forward(text: &str) -> Option<Forward> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|line| is_forward_marker(line))?;
    let mut rest = lines[start + 1..]
        .iter()
        .skip_while(|line| line.trim().is_empty())
        .peekable();
    let (mut author, mut date) = (None, None);
    while let Some((name, value)) = rest.peek().and_then(|line| header(line)) {
        if FROM_NAMES.contains(&name.as_str()) {
            author = author_of(value);
        } else if DATE_NAMES.contains(&name.as_str()) && !value.is_empty() {
            date = Some(value.to_owned());
        }
        rest.next();
    }
    let forwarded: Vec<&str> = rest.copied().collect();
    Some(Forward {
        typed: lines[..start].join("\n").trim().to_owned(),
        author,
        date,
        text: forwarded.join("\n").trim().to_owned(),
    })
}

/// `line` as a header line: its lowercase name and its trimmed value.
/// A line whose name before `:` is not in [`HEADER_NAMES`] is not one.
fn header(line: &str) -> Option<(String, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim().to_lowercase();
    HEADER_NAMES
        .contains(&name.as_str())
        .then(|| (name, value.trim()))
}

/// The name in a `From:` value (`Anna <anna@…>`, `"Anna" <anna@…>`), or
/// its address when it has none.
fn author_of(value: &str) -> Option<String> {
    let author = match value.split_once('<') {
        Some((name, address)) => {
            let name = name.trim().trim_matches('"').trim();
            if name.is_empty() {
                address.trim_end().trim_end_matches('>').trim()
            } else {
                name
            }
        }
        None => value,
    };
    (!author.is_empty()).then(|| author.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> Forward {
        split_forward(text).unwrap_or_else(|| panic!("no forward in {text:?}"))
    }

    #[test]
    fn pulse_forwards_are_recognized() {
        // What `pulse-mime`'s `build.rs` writes (`forward_block`).
        let text = "Here's what he wrote\n\n\
            ---------- Forwarded message ---------\n\
            From: Karol Example <karol@pulse.example>\n\
            Date: Wed, 16 Dec 2026 14:18:00 +0000\n\
            Subject: Keys\n\
            To: anna@pulse.example\n\
            \n\
            Friday at 10 is fine.\n\
            I'll leave the keys at the front desk.";
        assert_eq!(
            split(text),
            Forward {
                typed: "Here's what he wrote".into(),
                author: Some("Karol Example".into()),
                date: Some("Wed, 16 Dec 2026 14:18:00 +0000".into()),
                text: "Friday at 10 is fine.\nI'll leave the keys at the front desk.".into(),
            }
        );
    }

    #[test]
    fn apple_forwards_are_recognized() {
        let text = "And we have a van\n\n\
            Begin forwarded message:\n\
            \n\
            From: \"Julia\" <julia@pulse.example>\n\
            Subject: Moving\n\
            Date: 16 December 2026 at 09:12:40 GMT+1\n\
            To: Anna <anna@pulse.example>\n\
            \n\
            You can borrow my van on Saturday.\n";
        assert_eq!(
            split(text),
            Forward {
                typed: "And we have a van".into(),
                author: Some("Julia".into()),
                date: Some("16 December 2026 at 09:12:40 GMT+1".into()),
                text: "You can borrow my van on Saturday.".into(),
            }
        );
    }

    #[test]
    fn russian_forwards_are_recognized() {
        let text = "Смотри\n\n\
            ---------- Пересланное сообщение ---------\n\
            От: <oleg@pulse.example>\n\
            Тема: Ключи\n\
            Дата: среда, 16 декабря 2026 г. в 14:18\n\
            Кому: anna@pulse.example\n\
            \n\
            Ключи у консьержа.";
        assert_eq!(
            split(text),
            Forward {
                typed: "Смотри".into(),
                author: Some("oleg@pulse.example".into()),
                date: Some("среда, 16 декабря 2026 г. в 14:18".into()),
                text: "Ключи у консьержа.".into(),
            }
        );
    }

    #[test]
    fn text_without_a_forward_is_left_alone() {
        assert_eq!(split_forward("Lunch at noon?\n\nFrom: me"), None);
        assert_eq!(
            split_forward("> ---------- Forwarded message ---------"),
            None
        );
        assert_eq!(split_forward(""), None);
    }

    #[test]
    fn a_forward_without_typed_text() {
        let text = "\n\n---------- Forwarded message ---------\n\
            From: karol@pulse.example\n\nSee you";
        let forward = split(text);
        assert_eq!(forward.typed, "");
        assert_eq!(forward.author.as_deref(), Some("karol@pulse.example"));
        assert_eq!(forward.date, None);
        assert_eq!(forward.text, "See you");
    }

    #[test]
    fn a_forward_with_a_missing_from_line_has_no_author() {
        let text = "FYI\n---------- Forwarded message ---------\n\
            Subject: Keys\nDate: Wed\n\nSee you";
        let forward = split(text);
        assert_eq!(forward.author, None);
        assert_eq!(forward.date.as_deref(), Some("Wed"));
        assert_eq!(forward.text, "See you");
    }

    #[test]
    fn only_known_header_names_end_the_header_block() {
        // A forward with no header lines whose text starts with a link:
        // `https:` is not a header name, so the line stays in the text.
        let text = "Look\n---------- Forwarded message ---------\n\
            https://pulse.example/keys\nNote: bring the van\n\nSee you";
        let forward = split(text);
        assert_eq!(forward.author, None);
        assert_eq!(
            forward.text,
            "https://pulse.example/keys\nNote: bring the van\n\nSee you"
        );
        // Known names are read in any case, `Sent`/`Cc` and Russian too.
        let text = "---------- Forwarded message ---------\n\
            FROM: Karol <karol@pulse.example>\nSent: Wed\nCc: x@pulse.example\n\
            Копия: y@pulse.example\nОтправлено: Ср\nhttps://pulse.example\n\nSee you";
        let forward = split(text);
        assert_eq!(forward.author.as_deref(), Some("Karol"));
        assert_eq!(forward.text, "https://pulse.example\n\nSee you");
    }

    #[test]
    fn markers_ignore_dashes_spaces_and_case() {
        assert!(is_forward_marker("  -------- FORWARDED MESSAGE --------  "));
        assert!(is_forward_marker("Begin forwarded message:"));
        assert!(!is_forward_marker("forwarded message follows"));
    }

    #[test]
    fn debug_hides_the_forward() {
        let forward = split(
            "Typed secret\n---------- Forwarded message ---------\n\
             From: Karol <karol@pulse.example>\nDate: Wed\n\nBody secret",
        );
        let debug = format!("{forward:?}");
        for hidden in ["secret", "Karol", "karol@", "Wed"] {
            assert!(!debug.contains(hidden), "{debug}");
        }
    }
}
