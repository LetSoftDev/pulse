//! Reactions (ADR 0038): what is read as one, what is not, and what is sent.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::Timestamp;
use pulse_core::model::{Composition, IncomingMessage, OutgoingMessage, Reaction};
use pulse_core::testing::fixtures::{OWNER, mailbox};
use pulse_mime::{build_content, build_message, parse_content, parse_message};

const GMAIL: &str = "text/vnd.google.email-reaction+json";

fn parse(raw: &str) -> IncomingMessage {
    let raw = raw.replace('\n', "\r\n");
    parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap()
}

/// The header of a mail that answers `m1`, up to its type.
const HEADER: &str = "From: Anna <anna@pulse.example>\nTo: me@pulse.example\n\
    Subject: Re: Friday\nIn-Reply-To: <m1@pulse.example>\nMIME-Version: 1.0\n";

fn mail(content_type: &str, disposition: &str, body: &str) -> IncomingMessage {
    let disposition = match disposition {
        "" => String::new(),
        value => format!("Content-Disposition: {value}\n"),
    };
    parse(&format!(
        "{HEADER}Content-Type: {content_type}; charset=utf-8\n{disposition}\n{body}\n"
    ))
}

/// A multipart of `kind` with `parts`, each a type, a disposition line (or
/// none) and a body.
fn multipart(kind: &str, parts: &[(&str, &str, &str)]) -> IncomingMessage {
    let mut raw = format!("{HEADER}Content-Type: multipart/{kind}; boundary=b\n\n");
    for (content_type, disposition, body) in parts {
        raw.push_str(&format!("--b\nContent-Type: {content_type}\n"));
        if !disposition.is_empty() {
            raw.push_str(&format!("Content-Disposition: {disposition}\n"));
        }
        raw.push_str(&format!("\n{body}\n"));
    }
    parse(&(raw + "--b--\n"))
}

fn emoji(message: &IncomingMessage) -> Option<String> {
    message.reaction.as_ref().map(Reaction::text)
}

const PLAIN: (&str, &str, &str) = ("text/plain; charset=utf-8", "", "Anna reacted via Gmail 👍");
const HTML: (&str, &str, &str) = (
    "text/html; charset=utf-8",
    "",
    "<p>👍</p><p>Anna reacted via <a href=\"https://mail.example\">Gmail</a></p>",
);
const THUMB: &str = r#"{"version": 1, "emoji": "👍"}"#;

/// Whole mails, encoded as Gmail and a program after RFC 9078 do it.
#[test]
fn both_forms_are_read() {
    for raw in [
        include_str!("fixtures/reaction_gmail.eml"),
        include_str!("fixtures/reaction_standard.eml"),
    ] {
        let message = parse(raw);
        assert_eq!(emoji(&message).as_deref(), Some("👍"));
        assert_eq!(message.body_text, "👍");
        assert_eq!(message.in_reply_to.as_deref(), Some("m1@pulse.example"));
    }
}

#[test]
fn what_gmail_sends_is_the_emoji_alone() {
    let message = multipart("alternative", &[PLAIN, (GMAIL, "", THUMB), HTML]);
    assert_eq!(emoji(&message).as_deref(), Some("👍"));
    assert_eq!(message.body_text, "👍");
    assert_eq!((message.body_html, message.quoted_text), (None, None));
    assert!(message.attachments.is_empty());
    assert_eq!(message.subject.as_deref(), Some("Re: Friday"));
    assert_eq!(message.in_reply_to.as_deref(), Some("m1@pulse.example"));

    // Alone, and marked to be shown.
    assert_eq!(emoji(&mail(GMAIL, "", THUMB)).as_deref(), Some("👍"));
    for disposition in ["", "inline"] {
        let message = multipart("alternative", &[PLAIN, (GMAIL, disposition, THUMB)]);
        assert_eq!(emoji(&message).as_deref(), Some("👍"), "{disposition}");
    }
}

#[test]
fn what_gmail_would_not_take_is_ordinary_mail() {
    for json in [
        r#"{"version": "1", "emoji": "👍"}"#,
        r#"{"version": 2, "emoji": "👍"}"#,
        r#"{"emoji": "👍"}"#,
        r#"{"version": 1, "emoji": "ok"}"#,
        r#"{"version": 1, "emoji": "👍👍"}"#,
        r#"{"version": 1, "emoji": "👍 👍"}"#,
        r#"{"version": 1, "emoji": ["👍"]}"#,
        r#"{"version": 1}"#,
        "[]",
        "👍",
        "",
    ] {
        let message = multipart("alternative", &[PLAIN, (GMAIL, "", json), HTML]);
        assert_eq!(message.reaction, None, "{json}");
        assert_eq!(message.body_text, "Anna reacted via Gmail 👍", "{json}");
    }
    let attached = multipart("mixed", &[PLAIN, (GMAIL, "attachment", THUMB)]);
    assert_eq!(attached.reaction, None);
    assert_eq!(attached.attachments.len(), 1);
}

#[test]
fn the_standard_form_is_read() {
    let plain = "text/plain";
    let message = mail(plain, "reaction", "👍 🎉");
    assert_eq!(emoji(&message).as_deref(), Some("👍 🎉"));
    let message = multipart("alternative", &[(PLAIN.0, "Reaction", "👍"), HTML]);
    assert_eq!(emoji(&message).as_deref(), Some("👍"));
    for (disposition, text) in [("reaction", "+1"), ("reaction", ""), ("inline", "👍")] {
        let message = mail(plain, disposition, text);
        assert_eq!(message.reaction, None, "{disposition} {text}");
        assert_eq!(message.body_text, text);
    }
}

/// Nothing that somebody wrote or attached is lost for an emoji.
#[test]
fn a_reaction_with_more_in_the_mail_is_ordinary_mail() {
    let standard = (PLAIN.0, "reaction", "👍");
    let words = (PLAIN.0, "", "And bring the plans.");
    for emoji in [standard, (GMAIL, "", THUMB)] {
        let message = multipart("mixed", &[emoji, words]);
        assert_eq!(message.reaction, None);
        assert!(message.body_text.contains("bring the plans"));
    }
    let html = multipart("mixed", &[standard, HTML]);
    assert_eq!(html.reaction, None);
    assert!(html.body_html.is_some());

    // Whatever wraps it; one part alone in there is still the emoji.
    let wrapped = |inner: &str| {
        let inner = format!("--c\n{inner}--c--\n");
        multipart("mixed", &[("multipart/mixed; boundary=c", "", &inner)])
    };
    let thumb = "Content-Type: text/plain; charset=utf-8\nContent-Disposition: reaction\n\n👍\n";
    assert_eq!(emoji(&wrapped(thumb)).as_deref(), Some("👍"));
    let message = wrapped(&format!(
        "{thumb}--c\nContent-Type: text/plain\n\nAnd bring the plans.\n"
    ));
    assert_eq!(message.reaction, None);
    assert!(message.body_text.contains("bring the plans"));

    let file = ("application/pdf", "attachment; filename=plan.pdf", "x");
    for first in [standard, (GMAIL, "", THUMB)] {
        let message = multipart("mixed", &[first, file]);
        assert_eq!(message.reaction, None);
        let names: Vec<_> = message.attachments.iter().map(|a| &a.file_name).collect();
        assert!(names.iter().any(|name| *name == "plan.pdf"), "{names:?}");
    }

    let letter = "I thought about it. ".repeat(100);
    let quoted = format!("See below\n\nOn Mon, Ben wrote:\n> {letter}");
    let html = format!("<p>{letter}</p>");
    for (long, kind) in [(&letter, PLAIN.0), (&quoted, PLAIN.0), (&html, HTML.0)] {
        let parts = [PLAIN, (kind, "", long.as_str()), (GMAIL, "", THUMB)];
        // The first plain text is the one shown.
        let parts = if kind == HTML.0 {
            &parts[..]
        } else {
            &parts[1..]
        };
        assert_eq!(multipart("alternative", parts).reaction, None, "{kind}");
    }
    // A picture that only the HTML shows.
    let picture = "--c\nContent-Type: text/html\n\n<img src=\"cid:p\">\n\
        --c\nContent-Type: image/png\nContent-ID: <p>\n\nx\n--c--\n";
    let related = ("multipart/related; boundary=c", "", picture);
    let message = multipart("alternative", &[PLAIN, (GMAIL, "", THUMB), related]);
    assert_eq!(message.reaction, None);
}

/// One inside a forwarded message is a part of that message.
#[test]
fn a_forwarded_reaction_is_a_file() {
    let inner = format!("{HEADER}Content-Type: {GMAIL}\n\n{THUMB}");
    let message = multipart("mixed", &[PLAIN, ("message/rfc822", "", &inner)]);
    assert_eq!(message.reaction, None);
    assert_eq!(message.attachments.len(), 1);
}

fn outgoing(emoji: &str) -> OutgoingMessage {
    let reply = OutgoingMessage {
        message_id: "r1@pulse.example".into(),
        from: mailbox(OWNER, None),
        to: vec![mailbox("anna@pulse.example", None)],
        cc: Vec::new(),
        bcc: Vec::new(),
        date: Timestamp::from_millis(1_797_501_600_000),
        subject: Some("Re: Friday".into()),
        body_text: String::new(),
        reaction: None,
        signature: Some("Regards".into()),
        composition: Composition::Reply {
            in_reply_to: Some("m1@pulse.example".into()),
            references: vec!["m0@pulse.example".into(), "m1@pulse.example".into()],
            original: None,
        },
        attachments: Vec::new(),
        key: None,
    };
    reply.into_reaction(Reaction::parse(emoji).unwrap())
}

/// It is what they see: the last of the alternatives.
#[test]
fn people_without_reactions_get_a_sentence() {
    let sent = |name: Option<&str>, on: &str| {
        let mut message = outgoing("👍");
        message.from = mailbox(OWNER, name);
        if let Some(reaction) = &mut message.reaction {
            reaction.on = on.to_owned();
        }
        let raw = build_message(&message).unwrap();
        let read = parse_message(&raw, Timestamp::from_millis(0)).unwrap();
        assert_eq!(emoji(&read).as_deref(), Some("👍"));
        let raw = mail_parser::MessageParser::default().parse(&raw).unwrap();
        let html = raw
            .root()
            .parts()
            .find(|part| part.is_content_type("text", "html"));
        html.unwrap().text().unwrap().trim().to_owned()
    };
    assert_eq!(
        sent(Some("Me & Co"), "Is 2 < 3?"),
        "<p>Me &amp; Co reacted 👍 to: Is 2 &lt; 3?</p>"
    );
    let address = format!("<p>{OWNER} reacted 👍 to a message</p>");
    assert_eq!(sent(None, ""), address);
}

#[test]
fn what_pulse_sends_reads_as_one_in_every_form() {
    let raw = build_message(&outgoing("❤️")).unwrap();
    let message = parse_message(&raw, Timestamp::from_millis(0)).unwrap();
    assert_eq!(emoji(&message).as_deref(), Some("❤️"));
    assert_eq!(message.in_reply_to.as_deref(), Some("m1@pulse.example"));
    assert_eq!(message.references.len(), 2);

    let text = String::from_utf8(raw).unwrap();
    assert!(!text.contains("Regards"));
    let at = |what: &str| {
        text.find(what)
            .unwrap_or_else(|| panic!("{what} in {text}"))
    };
    assert!(at("multipart/alternative") < at("text/plain"));
    assert!(at("text/plain") < at("Content-Disposition: reaction"));
    assert!(at("Content-Disposition: reaction") < at(GMAIL));
    assert!(at(GMAIL) < at("text/html"));
    // Each form is enough without the other.
    let gmail_only = text.replace("Content-Disposition: reaction\r\n", "");
    let parts = text.split("\r\n--").filter(|part| !part.contains(GMAIL));
    let standard_only = parts.collect::<Vec<_>>().join("\r\n--");
    for one in [gmail_only, standard_only] {
        let message = parse_message(one.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert_eq!(emoji(&message).as_deref(), Some("❤️"), "{one}");
    }
}

#[test]
fn an_encrypted_one_is_a_reaction_inside() {
    let content = build_content(&outgoing("🎉")).unwrap();
    let read = parse_content(&content).unwrap().content;
    assert_eq!(read.reaction, Reaction::parse("🎉"));
    assert_eq!(read.subject.as_deref(), Some("Re: Friday"));
}
