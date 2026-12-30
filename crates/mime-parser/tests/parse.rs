//! Parsing the synthetic `.eml` fixtures in `tests/fixtures/` (ENGINEERING
//! §6): one file per kind of mail Pulse must read correctly.
//!
//! These are characterization tests. They were written after the parser,
//! whose unit tests drove its design, and they record what it does with
//! each kind of mail, so a change in behaviour shows up as a failing
//! fixture. When one fails, decide whether the new behaviour is right
//! before changing the expectation; never edit the fixture to make it pass.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::model::{FiledMessage, IncomingMessage, MessageKind};
use pulse_core::{CoreError, EmailAddress, Timestamp};
use pulse_mime::{MimeError, attachment_content, parse_message};

const FALLBACK: Timestamp = Timestamp::from_millis(1_234);

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn parse(name: &str) -> IncomingMessage {
    parse_message(&fixture(name), FALLBACK).unwrap()
}

fn owner() -> EmailAddress {
    EmailAddress::parse("me@pulse.example").unwrap()
}

#[test]
fn plain_text_mail() {
    let message = parse("plain.eml");
    assert_eq!(message.message_id.as_deref(), Some("plain-1@pulse.example"));
    assert_eq!(message.from.address.as_str(), "anna@pulse.example");
    assert_eq!(message.from.name.as_deref(), Some("Anna Novak"));
    assert_eq!(message.to[0].address.as_str(), "me@pulse.example");
    assert_eq!(message.cc[0].address.as_str(), "bob@pulse.example");
    assert_eq!(message.subject.as_deref(), Some("Lunch tomorrow"));
    assert_eq!(message.date, Timestamp::from_millis(1_797_498_000_000));
    assert_eq!(message.body_text, "Shall we have lunch at noon?\nAnna");
    assert_eq!(message.quoted_text, None);
    assert_eq!(message.body_html, None);
    assert!(message.attachments.is_empty());
    assert!(!message.seen);
    assert_eq!(message.location, None);
}

#[test]
fn html_only_mail_gets_text_and_its_quote_split() {
    let message = parse("html_only.eml");
    assert_eq!(message.body_text, "Works for me.");
    let quote = message.quoted_text.unwrap();
    assert!(quote.starts_with("On Wed, Dec 16"), "{quote}");
    assert!(quote.ends_with("\nFriday at ten?"), "{quote}");
    assert!(message.body_html.unwrap().contains("<blockquote"));
    assert!(!message.html_omitted);
    assert_eq!(message.in_reply_to.as_deref(), Some("plan-1@pulse.example"));
    assert_eq!(
        message.references,
        ["plan-0@pulse.example", "plan-1@pulse.example"]
    );
}

#[test]
fn the_sign_in_code_is_found_in_a_page_of_tables() {
    let message = parse("sign_in_code.eml");
    let code = pulse_core::rules::sign_in_code(message.subject.as_deref(), &message.body_text);
    assert_eq!(code.as_deref(), Some("482913"), "{}", message.body_text);
}

#[test]
fn attachments_are_listed_with_imap_part_numbers() {
    let raw = fixture("attachments.eml");
    let message = parse_message(&raw, FALLBACK).unwrap();
    // The text converter drops images, alt text included.
    assert_eq!(message.body_text, "Here you go.");
    let found: Vec<_> = message
        .attachments
        .iter()
        .map(|a| {
            (
                a.part_path.as_str(),
                a.file_name.as_str(),
                a.mime_type.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("2", "plan.pdf", "application/pdf"),
            ("3", "message.eml", "message/rfc822"),
        ],
        "the inline logo is part of the HTML, not an attachment"
    );
    assert_eq!(message.attachments[0].size, 13);
    assert_eq!(attachment_content(&raw, "2").unwrap(), b"%PDF-1.4 fake");
    let inner = String::from_utf8(attachment_content(&raw, "3").unwrap()).unwrap();
    assert!(inner.contains("Subject: Old thread"), "{inner}");
    assert!(matches!(
        attachment_content(&raw, "7"),
        Err(MimeError::NoSuchPart)
    ));
}

/// A photo pasted into a mail (Apple Mail, iOS) is inline media shown in
/// the body. RFC 8621, which `mail-parser` 1.x follows, does not count it
/// as an attachment; the chat has no other way to show it, so Pulse does.
#[test]
fn inline_photos_are_attachments() {
    let raw = fixture("inline_photo.eml");
    let message = parse_message(&raw, FALLBACK).unwrap();
    assert_eq!(message.body_text, "Look at this view:\nNice, right?");
    let found: Vec<_> = message
        .attachments
        .iter()
        .map(|a| {
            (
                a.part_path.as_str(),
                a.file_name.as_str(),
                a.mime_type.as_str(),
            )
        })
        .collect();
    assert_eq!(found, [("2", "office.jpg", "image/jpeg")]);
    assert_eq!(
        attachment_content(&raw, "2").unwrap(),
        [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]
    );
}

/// Containers nest their parts' numbers (an AppleDouble file is its
/// resource fork and its data, 2.1 and 2.2); a digest's parts are messages;
/// a calendar invitation is an attachment, not body text.
#[test]
fn nested_containers_digests_and_invitations_are_listed() {
    let raw = fixture("structure.eml");
    let message = parse_message(&raw, FALLBACK).unwrap();
    assert_eq!(message.body_text, "See the attached.");
    let found: Vec<_> = message
        .attachments
        .iter()
        .map(|a| {
            (
                a.part_path.as_str(),
                a.file_name.as_str(),
                a.mime_type.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("2.1", "attachment", "application/applefile"),
            ("2.2", "plan.pdf", "application/pdf"),
            ("3", "attachment", "text/calendar"),
            ("4.1", "message.eml", "message/rfc822"),
            ("4.2", "message.eml", "message/rfc822"),
        ]
    );
    assert_eq!(attachment_content(&raw, "2.2").unwrap(), b"%PDF");
    let first = String::from_utf8(attachment_content(&raw, "4.1").unwrap()).unwrap();
    assert!(
        first.contains("Subject: First") && first.contains("digest one"),
        "{first}"
    );
}

#[test]
fn encoded_headers_and_legacy_charsets_are_decoded() {
    let message = parse("unicode_headers.eml");
    assert_eq!(message.from.name.as_deref(), Some("Анна Новак"));
    assert_eq!(message.to[0].name.as_deref(), Some("Jörg"));
    assert_eq!(message.subject.as_deref(), Some("Отчёт за декабрь"));
    assert_eq!(message.body_text, "Привет! Отчёт готов.");
    assert_eq!(message.attachments[0].file_name, "Отчёт.pdf");
    assert_eq!(message.date, Timestamp::from_millis(1_797_501_600_000));
}

/// Charsets still found in Russian-language mail, and one multi-byte
/// charset: each body is "Привет" (Shift_JIS: "ハロー"). All but KOI8-R and
/// Windows-1251 need `mail-parser`'s `full_encoding` feature.
#[test]
fn legacy_charsets_are_decoded() {
    let cases: [(&str, &[u8], &str); 6] = [
        ("koi8-r", b"\xf0\xd2\xc9\xd7\xc5\xd4", "Привет"),
        ("windows-1251", b"\xcf\xf0\xe8\xe2\xe5\xf2", "Привет"),
        ("iso-8859-5", b"\xbf\xe0\xd8\xd2\xd5\xe2", "Привет"),
        ("cp866", b"\x8f\xe0\xa8\xa2\xa5\xe2", "Привет"),
        ("x-mac-cyrillic", b"\x8f\xf0\xe8\xe2\xe5\xf2", "Привет"),
        ("shift_jis", b"\x83n\x83\x8d\x81[", "ハロー"),
    ];
    for (charset, body, expected) in cases {
        let mut raw = format!(
            "From: anna@pulse.example\r\nContent-Type: text/plain; charset={charset}\r\n\
             Content-Transfer-Encoding: 8bit\r\n\r\n"
        )
        .into_bytes();
        raw.extend_from_slice(body);
        let message = parse_message(&raw, FALLBACK).unwrap();
        assert_eq!(message.body_text, expected, "{charset}");
    }
}

#[test]
fn gmail_outlook_and_apple_quotes_are_split() {
    for (fixture, new_text, quote_start) in [
        (
            "gmail_reply.eml",
            "Numbers look right.",
            "On Wed, Dec 16, 2026",
        ),
        ("outlook_reply.eml", "Approved.", "________________"),
        (
            "apple_reply.eml",
            "Sure thing.\n\nSent from my iPhone",
            "> On 16 Dec 2026",
        ),
    ] {
        let message = parse(fixture);
        assert_eq!(message.body_text, new_text, "{fixture}");
        let quote = message.quoted_text.unwrap();
        assert!(quote.starts_with(quote_start), "{fixture}: {quote}");
        assert!(quote.contains("Please check the numbers."), "{fixture}");
    }
}

#[test]
fn mailing_lists_are_recognised_as_bulk() {
    let message = parse("mailing_list.eml");
    assert_eq!(
        message.headers.list_id.as_deref(),
        Some("Pulse Weekly <weekly.lists.pulse.example>")
    );
    assert!(message.headers.list_unsubscribe);
    assert_eq!(message.headers.precedence.as_deref(), Some("list"));
    let filed = FiledMessage::new(&[owner()], message);
    assert_eq!(filed.filing.kind, MessageKind::Bulk);
}

#[test]
fn mail_without_message_id_gets_a_stable_fallback() {
    let first = parse("no_message_id.eml");
    assert_eq!(first.message_id, None);
    let again = parse("no_message_id.eml");
    let first = FiledMessage::new(&[owner()], first).message_id_header;
    let again = FiledMessage::new(&[owner()], again).message_id_header;
    assert!(first.starts_with("pulse-fallback-"), "{first}");
    assert_eq!(first, again);
}

#[test]
fn hostile_html_yields_harmless_text() {
    let message = parse("hostile_html.eml");
    assert_eq!(message.body_text, "Please verify your account.");
    assert!(!message.body_text.contains("steal"));
}

#[test]
fn hostile_attachment_names_are_made_safe() {
    let names: Vec<String> = parse("path_traversal.eml")
        .attachments
        .into_iter()
        .map(|attachment| attachment.file_name)
        .collect();
    assert_eq!(
        names,
        ["authorized_keys", "evil.exe", "invoicefdp.exe", "_CON.txt"]
    );
}

#[test]
fn mail_without_a_sender_or_without_headers_is_a_protocol_error() {
    let error = parse_message(&fixture("no_sender.eml"), FALLBACK).unwrap_err();
    assert!(matches!(error, MimeError::NoSender));
    assert!(matches!(CoreError::from(error), CoreError::Protocol(_)));
    assert!(parse_message(b"", FALLBACK).is_err());
}

#[test]
fn a_missing_date_uses_the_fallback() {
    let raw = b"From: anna@pulse.example\nTo: me@pulse.example\n\nHi";
    assert_eq!(parse_message(raw, FALLBACK).unwrap().date, FALLBACK);
}
