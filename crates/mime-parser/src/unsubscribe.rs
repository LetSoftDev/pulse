//! The `List-Unsubscribe` headers of a message (RFC 2369, RFC 8058).

use mail_parser::{Header, Message};
use pulse_core::model::UnsubscribeHeaders;

use crate::{MimeError, parser};

/// The addresses read from one header: real ones list one or two.
pub const MAX_UNSUBSCRIBE_LINKS: usize = 10;
/// The longest address read. The codes in real ones reach some hundreds
/// of bytes.
pub const MAX_UNSUBSCRIBE_LINK_BYTES: usize = 8 * 1024;

/// What the message `raw` (its header alone is enough) says about
/// unsubscribing; `None` if it says nothing.
///
/// A message with the header twice was changed on its way or tries to
/// confuse: it offers nothing. The hosts are not checked here.
///
/// # Errors
///
/// [`MimeError`] if `raw` is not a message or too large.
pub fn unsubscribe_headers(raw: &[u8]) -> Result<Option<UnsubscribeHeaders>, MimeError> {
    let message = parser::parse(raw)?;
    if !message.headers().contains("List-Unsubscribe") {
        return Ok(None);
    }
    let links = the_only(&message, "List-Unsubscribe")
        .map(https_links)
        .unwrap_or_default();
    let post = the_only(&message, "List-Unsubscribe-Post");
    let one_click = !links.is_empty()
        && post.is_some_and(|value| {
            let value = value.trim_ascii();
            value.eq_ignore_ascii_case(b"List-Unsubscribe=One-Click")
        });
    Ok(Some(UnsubscribeHeaders { links, one_click }))
}

/// The raw value of the header `name` if the message has it exactly once.
fn the_only<'m>(message: &'m Message<'_>, name: &'static str) -> Option<&'m [u8]> {
    let mut found = message.headers().all(name);
    let first = found.next().map(|header: Header<'m>| header.raw_value());
    first.filter(|_| found.next().is_none())
}

/// The `https` addresses of a `<…>, <…>` list. What follows the first
/// thing that is not `<…>` is ignored, as RFC 2369 §2 asks.
fn https_links(value: &[u8]) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = value.trim_ascii();
    for _ in 0..MAX_UNSUBSCRIBE_LINKS {
        let Some(item) = rest.strip_prefix(b"<") else {
            break;
        };
        let Some(end) = item.iter().position(|byte| *byte == b'>') else {
            break;
        };
        links.extend(https_link(&item[..end]));
        rest = item[end + 1..].trim_ascii_start();
        // Some senders leave the comma out.
        rest = rest.strip_prefix(b",").unwrap_or(rest).trim_ascii_start();
    }
    links
}

/// The address between the brackets, without the white space that folding
/// a long line put into it; `None` for another scheme, control characters
/// or an endless one.
fn https_link(item: &[u8]) -> Option<String> {
    const SCHEME: &[u8] = b"https:";
    let unfolded: Vec<u8> = item
        .iter()
        .copied()
        .filter(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        .collect();
    let scheme = unfolded.get(..SCHEME.len())?;
    if unfolded.len() > MAX_UNSUBSCRIBE_LINK_BYTES || !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    String::from_utf8(unfolded)
        .ok()
        .filter(|link| !link.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE_CLICK: &str = "List-Unsubscribe-Post: List-Unsubscribe=One-Click";

    /// What a message with these header lines offers.
    fn offered(lines: &[&str]) -> Option<UnsubscribeHeaders> {
        let raw = format!("From: news@shop.example\r\n{}\r\n\r\n", lines.join("\r\n"));
        unsubscribe_headers(raw.as_bytes()).unwrap()
    }

    fn links(value: &str) -> Vec<String> {
        offered(&[&format!("List-Unsubscribe: {value}")])
            .unwrap()
            .links
    }

    #[test]
    fn a_message_without_the_header_says_nothing() {
        assert_eq!(offered(&["Subject: x"]), None);
        assert_eq!(offered(&[ONE_CLICK]), None);
    }

    #[test]
    fn only_https_addresses_are_kept_in_order() {
        assert_eq!(
            links(
                "<mailto:u@shop.example?subject=x>, <https://a.example/1>,\r\n <http://b.example>,<HTTPS://c.example/2>"
            ),
            ["https://a.example/1", "HTTPS://c.example/2"]
        );
        assert_eq!(links("<mailto:u@shop.example>"), [""; 0]);
    }

    #[test]
    fn a_folded_address_is_put_together() {
        assert_eq!(
            links("<https://a.example/\r\n\tlong/ code>"),
            ["https://a.example/long/code"]
        );
    }

    #[test]
    fn what_is_not_in_brackets_ends_the_list() {
        for value in [
            "https://a.example/1",
            "click <https://a.example/1>",
            "",
            "<https://a.example/1",
        ] {
            assert_eq!(links(value), [""; 0], "{value}");
        }
        assert_eq!(
            links("<https://a.example/1>, NO, <https://b.example>"),
            ["https://a.example/1"]
        );
    }

    #[test]
    fn a_missing_comma_does_not_end_the_list() {
        assert_eq!(
            links("<mailto:u@shop.example> <https://a.example/1>"),
            ["https://a.example/1"]
        );
    }

    #[test]
    fn hostile_addresses_are_dropped_and_counted() {
        assert_eq!(links("<https://a.example/\u{7}x>"), [""; 0]);
        let long = "x".repeat(MAX_UNSUBSCRIBE_LINK_BYTES);
        assert_eq!(links(&format!("<https://a.example/{long}>")), [""; 0]);
        let many = vec!["<https://a.example/1>"; MAX_UNSUBSCRIBE_LINKS * 3].join(",");
        assert_eq!(links(&many).len(), MAX_UNSUBSCRIBE_LINKS);
    }

    #[test]
    fn one_click_needs_both_headers_as_the_rfc_has_them() {
        let link = "List-Unsubscribe: <https://a.example/1>";
        let one_click = |lines: &[&str]| offered(lines).unwrap().one_click;
        assert!(one_click(&[link, ONE_CLICK]));
        assert!(one_click(&[
            link,
            "list-unsubscribe-post:  list-unsubscribe=one-click "
        ]));
        assert!(!one_click(&[link]));
        assert!(!one_click(&[
            link,
            "List-Unsubscribe-Post: List-Unsubscribe=No"
        ]));
        assert!(!one_click(&[link, ONE_CLICK, ONE_CLICK]));
        assert!(!one_click(&[
            "List-Unsubscribe: <mailto:u@shop.example>",
            ONE_CLICK
        ]));
    }

    #[test]
    fn a_doubled_header_offers_nothing() {
        let offer = offered(&[
            "List-Unsubscribe: <https://a.example/1>",
            "List-Unsubscribe: <https://b.example/2>",
            ONE_CLICK,
        ]);
        assert_eq!(offer, Some(UnsubscribeHeaders::default()));
    }

    /// Only the message's own header counts, not that of a forwarded one.
    #[test]
    fn an_attached_message_does_not_speak_for_this_one() {
        let raw = b"From: anna@pulse.example\r\nContent-Type: message/rfc822\r\n\r\n\
            From: news@shop.example\r\nList-Unsubscribe: <https://a.example/1>\r\n\r\nhi";
        assert_eq!(unsubscribe_headers(raw).unwrap(), None);
    }
}
