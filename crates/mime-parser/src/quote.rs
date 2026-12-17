//! Splits a reply into the new text and the quoted history (spec §3), so a
//! chat bubble shows only what the sender wrote. Only a trailing quote is
//! split off: text interleaved with quotes stays as written.

use pulse_core::rules::is_forward_subject;

/// Lines that start Outlook's quoted original, after which everything is
/// history (Outlook does not prefix it with `>`).
const OUTLOOK_SEPARATORS: &[&str] = &[
    "-----original message-----",
    "----- original message -----",
    "-----исходное сообщение-----",
    "----- исходное сообщение -----",
];

/// The line that starts an inline forward, lowercase and without the
/// dashes around it: Gmail, Thunderbird and Apple Mail, in English,
/// Russian, German and French, and Yandex.
const FORWARD_MARKERS: &[&str] = &[
    "forwarded message",
    "begin forwarded message:",
    "пересланное сообщение",
    "пересылаемое сообщение",
    "начало переадресованного сообщения:",
    "weitergeleitete nachricht",
    "message transféré",
];

/// Header names of Outlook's quoted block ("From: … Sent: … To: …
/// Subject: …"), English and Russian.
const FROM_HEADERS: &[&str] = &["from:", "от:", "von:", "de:"];
const DATE_HEADERS: &[&str] = &[
    "sent:",
    "date:",
    "отправлено:",
    "дата:",
    "gesendet:",
    "envoyé:",
];
const OTHER_HEADERS: &[&str] = &[
    "to:",
    "subject:",
    "кому:",
    "тема:",
    "an:",
    "betreff:",
    "à:",
    "objet:",
];

/// The new text and, if found, the trailing quote. A forward (by subject,
/// or by its forward header line) is never split: the forwarded text is
/// its content. Neither is a message that would be left without new text.
#[must_use]
pub fn split_quote(text: &str, subject: Option<&str>) -> (String, Option<String>) {
    let unsplit = || (text.trim_end().to_owned(), None);
    if is_forward(text, subject) {
        return unsplit();
    }
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = quote_start(&lines) else {
        return unsplit();
    };
    let new_text = lines[..start].join("\n").trim_end().to_owned();
    if new_text.trim().is_empty() {
        return unsplit();
    }
    let quote = lines[start..].join("\n").trim().to_owned();
    (new_text, Some(quote))
}

/// Whether the message is a forward: by its subject, or a line of `text`
/// that starts an inline forward.
pub(crate) fn is_forward(text: &str, subject: Option<&str>) -> bool {
    subject.is_some_and(is_forward_subject) || has_forward_marker(text)
}

/// Whether a line of `text` (not a quoted one) starts an inline forward.
fn has_forward_marker(text: &str) -> bool {
    text.lines().any(|line| {
        let marker = line.trim().trim_matches('-').trim().to_lowercase();
        FORWARD_MARKERS.contains(&marker.as_str())
    })
}

/// The first line of the trailing quote, if there is one.
fn quote_start(lines: &[&str]) -> Option<usize> {
    if let Some(start) = (0..lines.len()).find(|&i| starts_outlook_block(lines, i)) {
        return Some(start);
    }
    let first_quoted = trailing_quoted_lines(lines)?;
    Some(attribution_start(lines, first_quoted).unwrap_or(first_quoted))
}

/// Outlook's separator line, or its header block: a `From:` line with a
/// date header and a `To:`/`Subject:` header in the next five lines.
pub(crate) fn starts_outlook_block(lines: &[&str], index: usize) -> bool {
    let line = lines[index].trim().to_lowercase();
    if OUTLOOK_SEPARATORS.contains(&line.as_str()) {
        return true;
    }
    if line.len() >= 20 && line.chars().all(|c| c == '_') {
        return lines
            .get(index + 1)
            .is_some_and(|next| has_header(next, FROM_HEADERS));
    }
    if !has_header(&line, FROM_HEADERS) {
        return false;
    }
    let next = &lines[index + 1..lines.len().min(index + 6)];
    next.iter().any(|l| has_header(l, DATE_HEADERS))
        && next.iter().any(|l| has_header(l, OTHER_HEADERS))
}

fn has_header(line: &str, names: &[&str]) -> bool {
    let line = line.trim_start().to_lowercase();
    names.iter().any(|name| line.starts_with(name))
}

/// The first line of the block of `>` lines (and blank lines) that ends
/// the text, if the text ends with one.
fn trailing_quoted_lines(lines: &[&str]) -> Option<usize> {
    let mut start = None;
    for (index, line) in lines.iter().enumerate().rev() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.trim_start().starts_with('>') {
            break;
        }
        start = Some(index);
    }
    start
}

/// The attribution line ("On … Anna wrote:", in any language) just above
/// the quoted lines: a line ending with `:`, at most one blank line above
/// them. Gmail wraps long ones before the address, so a line ending with
/// `<` above it belongs to it too.
pub(crate) fn attribution_start(lines: &[&str], first_quoted: usize) -> Option<usize> {
    let mut index = first_quoted.checked_sub(1)?;
    if lines[index].trim().is_empty() {
        index = index.checked_sub(1)?;
    }
    if !lines[index].trim_end().ends_with(':') {
        return None;
    }
    match index.checked_sub(1) {
        Some(above) if lines[above].trim_end().ends_with('<') => Some(above),
        _ => Some(index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> (String, Option<String>) {
        split_quote(text, Some("Re: Plan"))
    }

    #[test]
    fn gmail_attribution_and_quote_are_split_off() {
        let text = "Sounds good.\n\nOn Wed, Dec 17, 2025 at 7:33 PM Anna Novak <\nanna@pulse.example> wrote:\n\n> Lunch at noon?\n> Anna\n";
        let (new, quote) = split(text);
        assert_eq!(new, "Sounds good.");
        let quote = quote.unwrap();
        assert!(quote.starts_with("On Wed"), "{quote}");
        assert!(quote.ends_with("> Anna"), "{quote}");
    }

    #[test]
    fn apple_and_russian_attributions_work_too() {
        let apple =
            "Yes!\n\n> On 17 Dec 2025, at 19:33, Anna <anna@pulse.example> wrote:\n> \n> Lunch?";
        assert_eq!(split(apple).0, "Yes!");
        let russian =
            "Да.\n\n17 дек. 2025 г., в 19:33, Анна <anna@pulse.example> написал(а):\n\n> Обед?";
        let (new, quote) = split(russian);
        assert_eq!(new, "Да.");
        assert!(quote.unwrap().starts_with("17 дек."));
    }

    #[test]
    fn outlook_blocks_are_split_off() {
        let headers = "Fine.\r\n\r\nFrom: Anna Novak <anna@pulse.example>\r\nSent: Wednesday, December 17, 2025 7:33 PM\r\nTo: Me <me@pulse.example>\r\nSubject: Plan\r\n\r\nLunch?";
        let (new, quote) = split(headers);
        assert_eq!(new, "Fine.");
        assert!(quote.unwrap().ends_with("Lunch?"));
        let separator = "Fine.\n-----Original Message-----\nFrom: anna@pulse.example\nLunch?";
        assert_eq!(split(separator).0, "Fine.");
        let underscores = format!("Fine.\n{}\nОт: Анна\nОбед?", "_".repeat(32));
        assert_eq!(split(&underscores).0, "Fine.");
    }

    #[test]
    fn interleaved_and_leading_quotes_stay() {
        let interleaved = "> Lunch?\nYes.\n> Where?\nCafe.";
        assert_eq!(split(interleaved), (interleaved.to_owned(), None));
        let only_quote = "On Monday Anna wrote:\n> Lunch?";
        assert_eq!(split(only_quote), (only_quote.to_owned(), None));
    }

    #[test]
    fn a_colon_line_without_a_quote_is_text() {
        let text = "Agenda for today:\n- budget\n- hiring";
        assert_eq!(split(text), (text.to_owned(), None));
        let from_line = "From: the team, with thanks.\nSee you.";
        assert_eq!(split(from_line), (from_line.to_owned(), None));
    }

    #[test]
    fn a_bare_trailing_quote_is_split_without_attribution() {
        let (new, quote) = split("Agreed.\n\n> Ship on Friday?");
        assert_eq!(new, "Agreed.");
        assert_eq!(quote.as_deref(), Some("> Ship on Friday?"));
    }

    #[test]
    fn forwards_are_never_split() {
        let text = "FYI\n\n-----Original Message-----\nFrom: anna@pulse.example\nLunch?";
        assert_eq!(split_quote(text, Some("Fwd: Plan")).1, None);
        assert_eq!(split_quote(text, Some("Plan")).0, "FYI");
    }

    /// Subjects get edited; the forward header line is what mail clients
    /// write in every case. Its `From:`/`Date:`/`Subject:` block must not
    /// be taken for Outlook's quoted reply.
    #[test]
    fn forwards_are_recognised_by_their_header_line() {
        for marker in [
            "---------- Forwarded message ---------",
            "-------- Forwarded Message --------",
            "Begin forwarded message:",
            "---------- Пересланное сообщение ---------",
        ] {
            let text = format!(
                "FYI\n\n{marker}\nFrom: Anna <anna@pulse.example>\nDate: Mon, 14 Dec 2026\n\
                 Subject: Plan\nTo: me@pulse.example\n\nLunch?"
            );
            assert_eq!(split_quote(&text, Some("Plan")).1, None, "{marker}");
        }
        let quoted = "Thanks\n\nAnna wrote:\n> ---------- Forwarded message ---------\n> Lunch?";
        assert!(
            split_quote(quoted, None).1.is_some(),
            "a quoted forward is still a quote"
        );
    }
}
