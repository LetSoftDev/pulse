//! Building outgoing mail and parsing it back: what the chat shows as the
//! local copy is exactly what recipients get.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::model::{
    Composition, FiledMessage, IncomingMessage, Message, OriginalMessage, OutgoingAttachment,
    OutgoingMessage,
};
use pulse_core::rules::{forward_subject, reply_subject};
use pulse_core::testing::fixtures::{OWNER, addr, incoming, mailbox};
use pulse_core::{AccountId, ConversationId, CoreError, Timestamp};
use pulse_mime::{MimeError, attachment_content, build_message, parse_message};

/// 17 Dec 2026 10:00:00 UTC.
const SENT_AT: Timestamp = Timestamp::from_millis(1_797_501_600_000);

fn outgoing(body: &str, composition: Composition) -> OutgoingMessage {
    OutgoingMessage {
        reaction: None,
        message_id: "new-1@pulse.example".into(),
        from: mailbox(OWNER, Some("Me Myself")),
        to: vec![mailbox("anna@pulse.example", Some("Анна Новак"))],
        cc: vec![mailbox("bob@pulse.example", None)],
        bcc: Vec::new(),
        date: SENT_AT,
        subject: Some("Plan".into()),
        body_text: body.into(),
        composition,
        attachments: Vec::new(),
        key: None,
        signature: None,
    }
}

fn round_trip(message: &OutgoingMessage) -> (Vec<u8>, IncomingMessage) {
    let raw = build_message(message).unwrap();
    let parsed = parse_message(&raw, Timestamp::from_millis(0)).unwrap();
    (raw, parsed)
}

/// A stored message from Anna, 16 Dec 2026 17:15 UTC, inside a thread.
fn original() -> Message {
    let mut received = incoming(
        "budget-1@pulse.example",
        "anna@pulse.example",
        &[OWNER],
        1_797_441_300_000,
    );
    received.from = mailbox("anna@pulse.example", Some("Anna Novak"));
    received.subject = Some("Budget".into());
    received.body_text = "Please check the numbers.\n\nThanks".into();
    received.references = vec!["root@pulse.example".into()];
    let filed = FiledMessage::new(&[addr(OWNER)], received);
    Message::from_filed(&filed, AccountId::new(), ConversationId::new())
}

#[test]
fn a_new_message_round_trips() {
    let (raw, parsed) = round_trip(&outgoing("Hi Anna!\nSee you.", Composition::New));
    assert_eq!(parsed.message_id.as_deref(), Some("new-1@pulse.example"));
    assert_eq!(parsed.from, mailbox(OWNER, Some("Me Myself")));
    assert_eq!(
        parsed.to,
        [mailbox("anna@pulse.example", Some("Анна Новак"))]
    );
    assert_eq!(parsed.cc, [mailbox("bob@pulse.example", None)]);
    assert_eq!(parsed.subject.as_deref(), Some("Plan"));
    assert_eq!(parsed.date, SENT_AT);
    assert_eq!(parsed.body_text, "Hi Anna!\nSee you.");
    assert_eq!(parsed.in_reply_to, None);
    let text = String::from_utf8(raw).unwrap();
    assert!(text.contains("Message-ID: <new-1@pulse.example>"), "{text}");
    assert!(!text.contains("Анна"), "non-ASCII headers are encoded");
}

#[test]
fn a_reply_threads_and_its_quote_is_split_back_off() {
    let mut reply = outgoing(
        "Numbers look right.",
        Composition::reply_to(&original(), false),
    );
    reply.subject = Some(reply_subject(original().subject.as_deref()));
    let (_, parsed) = round_trip(&reply);
    assert_eq!(parsed.subject.as_deref(), Some("Re: Budget"));
    assert_eq!(
        parsed.in_reply_to.as_deref(),
        Some("budget-1@pulse.example")
    );
    assert_eq!(
        parsed.references,
        ["root@pulse.example", "budget-1@pulse.example"]
    );
    assert_eq!(parsed.body_text, "Numbers look right.");
    assert_eq!(
        parsed.quoted_text.as_deref(),
        Some(
            "On Wed, 16 Dec 2026 17:15:00 +0000, Anna Novak <anna@pulse.example> wrote:\n\
             > Please check the numbers.\n>\n> Thanks"
        )
    );
}

/// The next message of a chat stays with it, and shows no quote.
/// The signature stands under the text, above the quote, below the line that
/// other programs know it by.
#[test]
fn a_signature_is_marked_as_one() {
    let mut message = outgoing("Fine.\n", Composition::reply_to(&original(), false));
    message.signature = Some("Me Myself\nPulse Ltd".into());
    let (_, parsed) = round_trip(&message);
    assert_eq!(parsed.body_text, "Fine.\n\n-- \nMe Myself\nPulse Ltd");
    assert!(parsed.quoted_text.unwrap().contains("the numbers"));

    // With files only, it is the whole text; other letters are encoded.
    let mut message = outgoing("", Composition::New);
    message.signature = Some("Аня".into());
    let (_, parsed) = round_trip(&message);
    assert_eq!(parsed.body_text, "-- \nАня");
}

#[test]
fn a_continuation_threads_without_a_quote() {
    let (_, parsed) = round_trip(&outgoing(
        "One more thing",
        Composition::continuation_of(&original()),
    ));
    assert_eq!(parsed.in_reply_to, None);
    assert_eq!(
        parsed.references,
        ["root@pulse.example", "budget-1@pulse.example"]
    );
    assert_eq!(parsed.body_text, "One more thing");
    assert_eq!(parsed.quoted_text, None);
}

#[test]
fn a_reply_to_mail_without_message_id_sends_no_local_id() {
    let mut received = incoming(
        "unused@pulse.example",
        "anna@pulse.example",
        &[OWNER],
        1_000,
    );
    received.message_id = None;
    received.references = vec!["root@pulse.example".into()];
    let filed = FiledMessage::new(&[addr(OWNER)], received);
    let original = Message::from_filed(&filed, AccountId::new(), ConversationId::new());
    let (raw, parsed) = round_trip(&outgoing("Seen.", Composition::reply_to(&original, false)));
    let text = String::from_utf8(raw).unwrap();
    assert!(!text.contains("In-Reply-To"), "{text}");
    assert!(!text.contains("pulse-fallback-"), "{text}");
    assert_eq!(parsed.references, ["root@pulse.example"]);
}

#[test]
fn a_forward_carries_the_original_and_is_not_split() {
    let mut forward = outgoing("FYI", Composition::forward(&original()));
    forward.subject = Some(forward_subject(original().subject.as_deref()));
    let (_, parsed) = round_trip(&forward);
    assert_eq!(parsed.subject.as_deref(), Some("Fwd: Budget"));
    assert_eq!(parsed.in_reply_to, None);
    assert_eq!(parsed.quoted_text, None);
    assert_eq!(
        parsed.body_text,
        "FYI\n\n---------- Forwarded message ---------\n\
         From: Anna Novak <anna@pulse.example>\n\
         Date: Wed, 16 Dec 2026 17:15:00 +0000\n\
         Subject: Budget\n\
         To: me@pulse.example\n\n\
         Please check the numbers.\n\nThanks"
    );
}

#[test]
fn attachments_round_trip_with_safe_names() {
    let mut message = outgoing("Files attached.", Composition::New);
    message.attachments = vec![
        OutgoingAttachment {
            file_name: "Отчёт за декабрь.pdf".into(),
            mime_type: "application/pdf".into(),
            content: b"%PDF-1.4 fake".to_vec(),
        },
        OutgoingAttachment {
            file_name: "../../secret.txt".into(),
            mime_type: "text/plain\r\nBcc: eve@pulse.example".into(),
            content: vec![0, 159, 146, 150],
        },
    ];
    let (raw, parsed) = round_trip(&message);
    let found: Vec<_> = parsed
        .attachments
        .iter()
        .map(|a| (a.file_name.as_str(), a.mime_type.as_str(), a.size))
        .collect();
    assert_eq!(
        found,
        [
            ("Отчёт за декабрь.pdf", "application/pdf", 13),
            ("secret.txt", "application/octet-stream", 4),
        ]
    );
    let first = &parsed.attachments[0].part_path;
    assert_eq!(attachment_content(&raw, first).unwrap(), b"%PDF-1.4 fake");
    let second = &parsed.attachments[1].part_path;
    assert_eq!(
        attachment_content(&raw, second).unwrap(),
        [0, 159, 146, 150]
    );
    assert!(!String::from_utf8_lossy(&raw).contains("Bcc"));
}

#[test]
fn header_values_cannot_inject_headers() {
    let mut message = outgoing("Hi", Composition::New);
    message.subject = Some("Plan\r\nBcc: eve@pulse.example".into());
    message.to = vec![mailbox(
        "anna@pulse.example",
        Some("Anna\r\nBcc: eve@pulse.example"),
    )];
    let (raw, parsed) = round_trip(&message);
    let text = String::from_utf8_lossy(&raw);
    assert!(!text.lines().any(|line| line.starts_with("Bcc:")), "{text}");
    assert_eq!(parsed.to.len(), 1);
    assert_eq!(parsed.cc.len(), 1);
}

#[test]
fn a_message_needs_a_recipient() {
    let mut message = outgoing("Hi", Composition::New);
    message.to.clear();
    message.cc.clear();
    let error = build_message(&message).unwrap_err();
    assert!(matches!(error, MimeError::NoRecipients));
    assert!(matches!(CoreError::from(error), CoreError::Validation(_)));
}

/// Bcc recipients get the mail through the SMTP envelope only: the bytes
/// every recipient (and the Sent copy) gets never name them.
#[test]
fn bcc_is_never_written_into_the_message() {
    let mut message = outgoing("Hi", Composition::New);
    message.bcc = vec![mailbox("dana@pulse.example", Some("Dana Secret"))];
    let (raw, parsed) = round_trip(&message);
    let text = String::from_utf8_lossy(&raw);
    assert!(!text.to_ascii_lowercase().contains("bcc"), "{text}");
    assert!(!text.contains("dana") && !text.contains("Secret"), "{text}");
    assert!(parsed.bcc.is_empty());
}

#[test]
fn a_bcc_only_message_is_valid_and_names_no_recipient() {
    let mut message = outgoing("Hi", Composition::New);
    message.to.clear();
    message.cc.clear();
    message.bcc = vec![mailbox("dana@pulse.example", None)];
    let (raw, parsed) = round_trip(&message);
    let text = String::from_utf8_lossy(&raw);
    // mail-builder quotes the group name, which RFC 5322 allows.
    assert!(text.contains("To: \"undisclosed-recipients\":;"), "{text}");
    assert!(!text.contains("dana"), "{text}");
    assert!(parsed.to.is_empty() && parsed.bcc.is_empty());
}

/// A Sent copy another client kept the Bcc header in.
#[test]
fn a_bcc_header_is_read_back() {
    let raw = b"From: me@pulse.example\r\nTo: anna@pulse.example\r\n\
Bcc: dana@pulse.example\r\nMessage-ID: <b1@pulse.example>\r\n\r\nHi\r\n";
    let parsed = parse_message(raw, Timestamp::from_millis(0)).unwrap();
    assert_eq!(parsed.bcc, vec![mailbox("dana@pulse.example", None)]);
}

#[test]
fn the_local_copy_files_as_outgoing_in_the_recipients_chat() {
    let (_, parsed) = round_trip(&outgoing("Hi", Composition::New));
    let filed = FiledMessage::new(&[addr(OWNER)], parsed);
    assert_eq!(filed.message_id_header, "new-1@pulse.example");
    assert_eq!(
        filed.filing.direction,
        pulse_core::model::Direction::Outgoing
    );
}

#[test]
fn an_original_without_text_still_quotes() {
    let original = OriginalMessage {
        from: mailbox("anna@pulse.example", None),
        to: Vec::new(),
        date: SENT_AT,
        subject: None,
        body_text: String::new(),
    };
    let reply = outgoing(
        "Got it.",
        Composition::Reply {
            in_reply_to: Some("x@pulse.example".into()),
            references: vec!["x@pulse.example".into()],
            original: Some(original),
        },
    );
    let (_, parsed) = round_trip(&reply);
    assert_eq!(parsed.body_text, "Got it.");
}

/// The stored MIME is sent and appended to Sent byte for byte, so it must
/// already use CRLF line ends: SMTP would otherwise rewrite bare CRs and
/// LFs, and the copy in Sent would differ from what recipients got
/// (`MailTransport::send`, `MailSession::append`).
#[test]
fn built_mail_uses_crlf_line_ends_only() {
    let body = "line one\nline two\r\nline three\rline four\n.dot\n";
    let mut message = outgoing(body, Composition::reply_to(&original(), false));
    message.subject = Some("Bare\nline\rends".into());
    message.attachments = vec![OutgoingAttachment {
        file_name: "notes.txt".into(),
        mime_type: "text/plain".into(),
        content: b"a\nb\rc\r\n".to_vec(),
    }];
    let raw = build_message(&message).unwrap();
    for (index, byte) in raw.iter().enumerate() {
        match byte {
            b'\r' => assert_eq!(raw.get(index + 1), Some(&b'\n'), "bare CR at {index}"),
            b'\n' => assert_eq!(
                raw.get(index.wrapping_sub(1)),
                Some(&b'\r'),
                "bare LF at {index}"
            ),
            _ => {}
        }
    }
}
