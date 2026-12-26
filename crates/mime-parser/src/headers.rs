//! Header values of a parsed message, converted to the core's types.

use mail_parser::{AddressList, Message, TextList};
use pulse_core::model::HeaderFacts;
use pulse_core::rules::normalize_message_id;
use pulse_core::{EmailAddress, Mailbox, Timestamp};

use crate::MimeError;
use crate::autocrypt::autocrypt_key;

/// The sender: the first valid `From` address, else the `Sender` header.
/// Mail without one cannot be filed (spec §3).
pub(crate) fn sender(message: &Message<'_>) -> Result<Mailbox, MimeError> {
    [message.from(), message.sender()]
        .into_iter()
        .flat_map(mailboxes)
        .next()
        .ok_or(MimeError::NoSender)
}

/// Every valid address of a header, groups flattened; invalid entries are
/// skipped so one bad recipient does not lose the message.
pub(crate) fn mailboxes(list: Option<AddressList<'_>>) -> Vec<Mailbox> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|entry| {
            let address = EmailAddress::parse(entry.address()?).ok()?;
            let name = entry
                .name()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned);
            Some(Mailbox::new(address, name))
        })
        .collect()
}

/// The Message-IDs of `In-Reply-To` or `References`, normalized, in
/// header order.
pub(crate) fn message_ids(list: Option<TextList<'_>>) -> Vec<String> {
    list.iter()
        .flat_map(TextList::iter)
        .filter_map(normalize_message_id)
        .collect()
}

/// The `Date` header, or `fallback` when it is missing or unreadable.
pub(crate) fn date(message: &Message<'_>, fallback: Timestamp) -> Timestamp {
    message
        .date()
        .filter(|date| date.is_valid())
        .and_then(|date| date.to_timestamp().checked_mul(1_000))
        .map_or(fallback, Timestamp::from_millis)
}

/// The headers the kind rules read (spec §3.1), as written, whitespace
/// collapsed.
pub(crate) fn header_facts(message: &Message<'_>) -> HeaderFacts {
    let raw = |name: &str| {
        message
            .headers()
            .get(name)
            .map(|header| String::from_utf8_lossy(header.raw_value()).into_owned())
            .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|value| !value.is_empty())
    };
    HeaderFacts {
        list_id: raw("List-Id"),
        list_unsubscribe: raw("List-Unsubscribe").is_some(),
        precedence: raw("Precedence"),
        auto_submitted: raw("Auto-Submitted"),
        delivery_report: is_delivery_report(message),
        autocrypt_key: autocrypt_key(message),
    }
}

/// `Content-Type: multipart/report; report-type=delivery-status`.
fn is_delivery_report(message: &Message<'_>) -> bool {
    message.content_type().is_some_and(|content| {
        let is =
            |value: Option<&str>, wanted| value.is_some_and(|v| v.eq_ignore_ascii_case(wanted));
        is(Some(content.ctype()), "multipart")
            && is(content.subtype(), "report")
            && is(content.attribute("report-type"), "delivery-status")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(headers: &str) -> Message<'static> {
        let raw = format!("{headers}\r\n\r\nbody\r\n");
        crate::parser::parse(raw.as_bytes()).unwrap().into_owned()
    }

    #[test]
    fn addresses_are_decoded_and_bad_ones_skipped() {
        let message = parse(
            "From: =?UTF-8?B?0JDQvdC90LA=?= <anna@pulse.example>\r\n\
             To: me@pulse.example, broken, Team: bob@pulse.example, \"\" <eve@pulse.example>;",
        );
        let from = sender(&message).unwrap();
        assert_eq!(from.address.as_str(), "anna@pulse.example");
        assert_eq!(from.name.as_deref(), Some("Анна"));
        let to: Vec<String> = mailboxes(message.to())
            .iter()
            .map(|mailbox| mailbox.address.as_str().to_owned())
            .collect();
        assert_eq!(
            to,
            ["me@pulse.example", "bob@pulse.example", "eve@pulse.example"]
        );
        assert_eq!(mailboxes(message.cc()), []);
    }

    #[test]
    fn a_delivery_report_is_told_from_other_reports() {
        for (content_type, expected) in [
            (
                "multipart/report; report-type=delivery-status; boundary=b",
                true,
            ),
            (
                "Multipart/Report; report-type=\"Delivery-Status\"; boundary=b",
                true,
            ),
            (
                "multipart/report; report-type=disposition-notification; boundary=b",
                false,
            ),
            ("multipart/mixed; boundary=b", false),
            ("text/plain", false),
        ] {
            let message = parse(&format!("Content-Type: {content_type}"));
            let facts = header_facts(&message);
            assert_eq!(facts.delivery_report, expected, "{content_type}");
        }
    }

    #[test]
    fn sender_falls_back_and_is_required() {
        let message = parse("Sender: list@pulse.example\r\nSubject: x");
        assert_eq!(
            sender(&message).unwrap().address.as_str(),
            "list@pulse.example"
        );
        let nobody = parse("From: undisclosed\r\nSubject: x");
        assert!(matches!(sender(&nobody), Err(MimeError::NoSender)));
    }

    #[test]
    fn message_ids_are_normalized() {
        let message = parse(
            "In-Reply-To: <p@pulse.example>\r\nReferences: <r@pulse.example>\r\n <p@pulse.example>",
        );
        assert_eq!(message_ids(message.in_reply_to()), ["p@pulse.example"]);
        assert_eq!(
            message_ids(message.references()),
            ["r@pulse.example", "p@pulse.example"]
        );
        assert_eq!(
            message_ids(parse("Subject: x").references()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn dates_fall_back_when_missing_or_broken() {
        let fallback = Timestamp::from_millis(42);
        let dated = parse("Date: Thu, 17 Dec 2026 10:00:00 +0100");
        assert_eq!(
            date(&dated, fallback),
            Timestamp::from_millis(1_797_498_000_000)
        );
        assert_eq!(date(&parse("Date: someday"), fallback), fallback);
        assert_eq!(date(&parse("Subject: x"), fallback), fallback);
    }

    #[test]
    fn list_and_bulk_headers_are_read() {
        let message = parse(
            "List-Id: News\r\n <news.shop.example>\r\nList-Unsubscribe: <mailto:u@shop.example>\r\n\
             Precedence:  bulk \r\nAuto-Submitted: auto-generated",
        );
        let facts = header_facts(&message);
        assert_eq!(facts.list_id.as_deref(), Some("News <news.shop.example>"));
        assert!(facts.list_unsubscribe);
        assert_eq!(facts.precedence.as_deref(), Some("bulk"));
        assert_eq!(facts.auto_submitted.as_deref(), Some("auto-generated"));
        assert_eq!(header_facts(&parse("Subject: x")), HeaderFacts::default());
    }
}
