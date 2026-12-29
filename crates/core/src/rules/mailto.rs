//! What a `mailto:` link asks for (RFC 6068, ADR 0033). Any website or
//! program can make one, so it only fills in what the user then sees.

use std::fmt;

use percent_encoding::percent_decode_str;

use crate::EmailAddress;
use crate::address::is_hidden;

/// The longest address mail can carry (RFC 5321, §4.5.3.1.3).
const MAX_ADDRESS_BYTES: usize = 254;
/// The most characters taken from the link's text.
const MAX_TEXT_CHARS: usize = 10_000;
/// More line ends in a row could push text out of sight.
const MAX_LINE_ENDS: usize = 3;
/// The most characters taken from its subject.
const MAX_SUBJECT_CHARS: usize = 200;

/// A `mailto:` link, as far as Pulse follows it.
///
/// `Debug` shows the shape only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MailtoLink {
    /// Who to write to: the first of the link's recipients. `None` if it
    /// names nobody (*Share by email* on a website).
    pub address: Option<EmailAddress>,
    /// The link's subject, as the first line, and its text. The subject of
    /// a chat's first message is its first line
    /// ([`opening_subject`](super::opening_subject)).
    pub text: String,
    /// The link names recipients that are not taken: Pulse writes to one
    /// person.
    pub others_left_out: bool,
}

impl MailtoLink {
    /// Reads `url`; `None` if it is no `mailto:` link.
    ///
    /// Blind copies are not added and other fields are ignored, `attach`
    /// above all: the page could add its own address, or a file of the
    /// user's, unnoticed.
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.trim().split_once(':')?;
        if !scheme.eq_ignore_ascii_case("mailto") {
            return None;
        }
        let rest = rest.split_once('#').map_or(rest, |(rest, _)| rest);
        let (path, fields) = rest.split_once('?').unwrap_or((rest, ""));
        let (mut to, mut copies) = (recipients(path), Vec::new());
        let (mut subject, mut body) = (None, None);
        for (name, value) in fields.split('&').filter_map(|field| field.split_once('=')) {
            match name.to_ascii_lowercase().as_str() {
                "to" => to.extend(recipients(value)),
                "cc" | "bcc" => copies.extend(recipients(value)),
                "subject" if subject.is_none() => subject = Some(one_line(&decoded(value))),
                "body" if body.is_none() => body = Some(plain(&decoded(value))),
                _ => {}
            }
        }
        let address = to.iter().flatten().next().cloned();
        // Also those that are no address Pulse can write to.
        let left_out = |other: &Option<EmailAddress>| other.is_none() || *other != address;
        let parts = [subject, body].into_iter().flatten();
        let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
        Some(Self {
            others_left_out: to.iter().chain(&copies).any(left_out),
            address,
            text: parts.join("\n\n"),
        })
    }
}

impl fmt::Debug for MailtoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailtoLink")
            .field("address", &self.address)
            .field("text", &self.text.len())
            .field("others_left_out", &self.others_left_out)
            .finish()
    }
}

/// Everyone in `list`; `None` for one that is no address Pulse can write to.
/// Commas between them may be encoded, and some programs write semicolons;
/// neither can be part of an [`EmailAddress`].
fn recipients(list: &str) -> Vec<Option<EmailAddress>> {
    let list = decoded(list);
    let named = list.split([',', ';']).map(str::trim);
    named
        .filter(|recipient| !recipient.is_empty())
        .map(address)
        .collect()
}

/// `anna@pulse.example` or `Anna <anna@pulse.example>`. Not one that could
/// look like another in the field: with characters that are not seen, or so
/// long that its end is out of sight.
fn address(recipient: &str) -> Option<EmailAddress> {
    let bare = recipient
        .rsplit_once('<')
        .map_or(recipient, |(_, bare)| bare);
    let bare = bare.strip_suffix('>').unwrap_or(bare);
    let unseen = |c| is_unseen(c) || matches!(c, '\u{200C}' | '\u{200D}');
    if bare.len() > MAX_ADDRESS_BYTES || bare.contains(unseen) {
        return None;
    }
    EmailAddress::parse(bare).ok()
}

/// Characters that take no place on the screen. The joiners U+200C and U+200D
/// are not among them: emoji and some scripts need them.
fn is_unseen(c: char) -> bool {
    is_hidden(c)
        || matches!(
            c,
            '\u{AD}' | '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
        )
        || matches!(c, '\u{E0000}'..='\u{E007F}')
}

/// `+` stays: only web forms write a space that way.
fn decoded(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

/// `text` on one line, cut at [`MAX_SUBJECT_CHARS`].
fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    let shown = line.chars().filter(|c| !is_unseen(*c));
    shown.take(MAX_SUBJECT_CHARS).collect()
}

/// `text` with plain line ends, no long gaps and without what cannot be seen,
/// cut at [`MAX_TEXT_CHARS`].
fn plain(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let shown = text
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !is_unseen(*c));
    let mut plain = String::new();
    let mut line_ends = 0;
    for c in shown.take(MAX_TEXT_CHARS) {
        if c == '\n' {
            line_ends += 1;
        } else if !c.is_whitespace() {
            line_ends = 0;
        }
        if line_ends <= MAX_LINE_ENDS {
            plain.push(c);
        }
    }
    plain.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(url: &str) -> MailtoLink {
        MailtoLink::parse(url).unwrap()
    }

    fn address(link: &MailtoLink) -> Option<&str> {
        link.address.as_ref().map(EmailAddress::as_str)
    }

    #[test]
    fn an_address_alone_is_enough() {
        for url in [
            "mailto:anna@pulse.example",
            "MAILTO:Anna%40Pulse.example",
            " mailto:anna@pulse.example?#top ",
            "mailto:?to=anna@pulse.example",
        ] {
            let link = parse(url);
            assert_eq!(address(&link), Some("anna@pulse.example"), "{url}");
            assert_eq!(link.text, "", "{url}");
            assert!(!link.others_left_out, "{url}");
        }
        assert_eq!(
            address(&parse("mailto:anna+news@pulse.example")),
            Some("anna+news@pulse.example")
        );
    }

    #[test]
    fn the_subject_is_the_first_line() {
        let link = parse(
            "mailto:help@shop.example?Subject=Order%2012%0D%0ABcc:%20x&body=Hello,%0D%0Awhere+is%20it%3F",
        );
        assert_eq!(link.text, "Order 12 Bcc: x\n\nHello,\nwhere+is it?");
        assert_eq!(parse("mailto:a@b.example?subject=Hi").text, "Hi");
        assert_eq!(parse("mailto:a@b.example?subject=&body=Hi").text, "Hi");
    }

    #[test]
    fn a_link_may_name_nobody() {
        for url in [
            "mailto:?subject=Look&body=https://news.example/a%3Fb=1",
            "mailto:not%20an%20address?subject=Look&body=https://news.example/a%3Fb=1",
        ] {
            let link = parse(url);
            assert_eq!(link.address, None);
            assert_eq!(link.text, "Look\n\nhttps://news.example/a?b=1");
            assert_eq!(link.others_left_out, url.contains("not"));
        }
    }

    #[test]
    fn only_the_first_recipient_is_taken() {
        for url in [
            "mailto:anna@pulse.example,boris@pulse.example",
            "mailto:anna@pulse.example%2Cboris@pulse.example",
            "mailto:anna@pulse.example?to=boris@pulse.example",
            "mailto:anna@pulse.example?cc=boris@pulse.example",
            "mailto:anna@pulse.example?BCC=boris@pulse.example",
            "mailto:anna@pulse.example;boris@pulse.example",
            "mailto:Anna%20%3Canna@pulse.example%3E,boris@pulse.example",
            "mailto:somebody,anna@pulse.example",
        ] {
            let link = parse(url);
            assert_eq!(address(&link), Some("anna@pulse.example"), "{url}");
            assert!(link.others_left_out, "{url}");
        }
        let twice = parse("mailto:anna@pulse.example?to=Anna@pulse.example");
        assert!(!twice.others_left_out);
    }

    #[test]
    fn an_address_that_could_look_like_another_is_not_taken() {
        let long = "x".repeat(MAX_ADDRESS_BYTES);
        for address in [
            // Shown as an address at bank.example.
            "%E2%80%AEelpmaxe.knab@troppus.example",
            "an%E2%80%8Bna@pulse.example",
            "an%E2%80%8Dna@pulse.example",
            "an%C2%ADna@pulse.example",
            &format!("{long}@pulse.example"),
        ] {
            let link = parse(&format!("mailto:{address}?body=Hi"));
            assert_eq!(link.address, None, "{address}");
            assert!(link.others_left_out, "{address}");
        }
    }

    #[test]
    fn files_and_unknown_fields_are_ignored() {
        let link = parse(
            "mailto:anna@pulse.example?attach=/etc/passwd&attachment=~/.ssh/id&in-reply-to=x&body=Hi",
        );
        assert_eq!(link.text, "Hi");
    }

    #[test]
    fn nothing_hidden_and_nothing_endless_comes_in() {
        let link = parse("mailto:a@b.example?body=a%00b%E2%80%AEc%09d%FF");
        assert_eq!(link.text, "abc\td\u{FFFD}");
        let link = parse("mailto:a@b.example?body=a%E2%80%8B%F3%A0%81%81%0A%0A%0A%0A%20%0A%20%0Ab");
        assert_eq!(link.text, "a\n\n\nb");
        let long = "x".repeat(MAX_TEXT_CHARS + 5);
        let link = parse(&format!("mailto:a@b.example?subject={long}&body={long}"));
        assert_eq!(link.text.len(), MAX_SUBJECT_CHARS + 2 + MAX_TEXT_CHARS);
    }

    #[test]
    fn other_links_are_not_for_pulse() {
        for url in ["https://a.example", "anna@pulse.example", "", "mailto"] {
            assert_eq!(MailtoLink::parse(url), None, "{url}");
        }
    }

    #[test]
    fn debug_shows_neither_address_nor_text() {
        let shown = format!("{:?}", parse("mailto:anna@pulse.example?body=secret"));
        assert!(
            !shown.contains("anna") && !shown.contains("secret"),
            "{shown}"
        );
    }
}
