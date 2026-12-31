//! Mail encrypted with OpenPGP, as the codec sees it from outside.

#![allow(clippy::unwrap_used)]

use pulse_core::model::{
    Composition, Encryption, IncomingMessage, OutgoingAttachment, OutgoingMessage,
};
use pulse_core::{EmailAddress, Mailbox, Timestamp};
use pulse_mime::{
    MimeError, attachment_content, build_content, build_encrypted, encrypted_content,
    parse_content, parse_message,
};

const RAW: &[u8] = include_bytes!("fixtures/encrypted.eml");

/// What Thunderbird puts inside: the subject, and a text with a file.
const CONTENT: &str = "Content-Type: multipart/mixed; boundary=\"inner\";\r\n \
     protected-headers=\"v1\"\r\nFrom: Eve <eve@pulse.example>\r\nSubject: The\r\n plan\r\n\
     Message-ID: <other@pulse.example>\r\n\r\n\
     --inner\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nAt noon\r\n\
     --inner\r\nContent-Type: text/csv; name=\"rows.csv\"\r\n\
     Content-Disposition: attachment; filename=\"rows.csv\"\r\n\r\n1,2\r\n--inner--\r\n";

fn parse(raw: &[u8]) -> IncomingMessage {
    parse_message(raw, Timestamp::from_millis(0)).unwrap()
}

#[test]
fn the_envelope_of_an_encrypted_message_is_no_file() {
    let message = parse(RAW);
    assert_eq!(message.encryption, Some(Encryption::NoKey));
    assert_eq!(message.body_text, "");
    assert!(message.attachments.is_empty());
    assert_eq!(message.subject.as_deref(), Some("..."));
    assert_eq!(message.headers.autocrypt.unwrap().key, b"KEY");
}

#[test]
fn the_encrypted_part_is_found() {
    let content = encrypted_content(RAW).unwrap().unwrap();
    let text = String::from_utf8(content).unwrap();
    assert!(text.starts_with("-----BEGIN PGP MESSAGE-----"), "{text}");
    assert!(text.trim_end().ends_with("-----END PGP MESSAGE-----"));
}

/// It is a part of its own: files and pictures are taken from it by the
/// same functions as from a whole message.
#[test]
fn what_was_encrypted_reads_like_any_message() {
    let content = parse_content(CONTENT.as_bytes()).unwrap().content;

    assert_eq!(content.encryption, None);
    assert_eq!(content.subject.as_deref(), Some("The plan"));
    assert_eq!(content.body_text, "At noon");
    assert_eq!(content.attachments.len(), 1);
    assert_eq!(content.attachments[0].file_name, "rows.csv");
    let file = attachment_content(CONTENT.as_bytes(), &content.attachments[0].part_path);
    assert_eq!(file.unwrap(), b"1,2");
}

/// It need not say who wrote it, nor have a header at all.
#[test]
fn content_without_a_sender_or_a_header_is_read() {
    for part in ["Content-Type: text/plain\n\nAt noon\n", "\r\nAt noon\r\n"] {
        let content = parse_content(part.as_bytes()).unwrap().content;
        assert_eq!(content.body_text, "At noon");
        assert_eq!(content.subject, None);
    }
}

#[test]
fn a_message_encrypted_twice_says_so() {
    assert!(parse_content(RAW).unwrap().content.encryption.is_some());
}

/// Text of its own beside the encrypted part would look protected too.
#[test]
fn an_encrypted_part_inside_of_a_message_is_a_file() {
    let raw = String::from_utf8(RAW.to_vec()).unwrap();
    let raw = raw.replace("multipart/encrypted", "multipart/mixed");
    let message = parse(raw.as_bytes());
    assert_eq!(message.encryption, None);
    assert!(!message.attachments.is_empty());
    assert_eq!(encrypted_content(raw.as_bytes()).unwrap(), None);
}

#[test]
fn an_empty_envelope_is_an_error() {
    let raw = String::from_utf8(RAW.to_vec())
        .unwrap()
        .replace("\r\n", "\n");
    let cut = raw.split("--outer\nContent-Type: application/octet").next();
    let error = encrypted_content(cut.unwrap().as_bytes());
    assert!(
        matches!(error, Err(MimeError::NoEncryptedPart)),
        "{error:?}"
    );
}

/// A message with everything that must not be seen on its way.
fn secret() -> OutgoingMessage {
    let mailbox = |address: &str, name: &str| {
        Mailbox::new(EmailAddress::parse(address).unwrap(), Some(name.into()))
    };
    OutgoingMessage {
        reaction: None,
        message_id: "new-1@pulse.example".into(),
        from: mailbox("me@pulse.example", "Me"),
        to: vec![mailbox("anna@pulse.example", "Анна Новак")],
        cc: vec![mailbox("ben@pulse.example", "Ben")],
        bcc: vec![mailbox("eve@pulse.example", "Eve")],
        date: Timestamp::from_millis(1_797_501_600_000),
        subject: Some("Зарплата".into()),
        body_text: "At noon\n-- \nMe".into(),
        composition: Composition::Reply {
            in_reply_to: Some("e1@pulse.example".into()),
            references: vec!["e1@pulse.example".into()],
            original: None,
        },
        attachments: vec![OutgoingAttachment {
            file_name: "rows.csv".into(),
            mime_type: "text/csv".into(),
            content: b"1,2".to_vec(),
        }],
        key: None,
        signature: None,
    }
}

/// The value of each `name` field in the header of `raw`, unfolded.
fn values(raw: &str, name: &str) -> Vec<String> {
    let header = raw.split("\r\n\r\n").next().unwrap();
    let header = header.replace("\r\n ", " ");
    let fields = header.lines().filter_map(|line| line.split_once(": "));
    let found = fields.filter(|(field, _)| *field == name);
    found.map(|(_, value)| value.to_owned()).collect()
}

#[test]
fn what_is_encrypted_has_the_whole_message() {
    let raw = build_content(&secret()).unwrap();

    let content = parse_content(&raw).unwrap().content;
    assert_eq!(content.subject.as_deref(), Some("Зарплата"));
    assert_eq!(content.body_text, "At noon\n-- \nMe");
    let file = attachment_content(&raw, &content.attachments[0].part_path);
    assert_eq!(file.unwrap(), b"1,2");
    let text = String::from_utf8(raw).unwrap();
    let kind = values(&text, "Content-Type");
    for part in [
        "multipart/mixed",
        "hp=\"cipher\"",
        "protected-headers=\"v1\"",
    ] {
        assert!(kind[0].contains(part), "{kind:?}");
    }
    assert!(!text.contains("eve@"), "{text}");

    let mut short = secret();
    short.attachments.clear();
    let text = String::from_utf8(build_content(&short).unwrap()).unwrap();
    let kind = values(&text, "Content-Type");
    for part in ["text/plain", "charset=\"utf-8\"", "hp=\"cipher\""] {
        assert!(kind[0].contains(part), "{kind:?}");
    }
}

/// RFC 9788: the header outside is repeated inside, so that a change on the
/// way shows.
#[test]
fn the_inside_says_what_stood_outside() {
    let content = String::from_utf8(build_content(&secret()).unwrap()).unwrap();
    let envelope = build_encrypted(&secret().envelope(), b"sealed".to_vec()).unwrap();
    let envelope = String::from_utf8(envelope).unwrap();
    let inside = values(&content, "HP-Outer");
    let names = [
        "Message-ID",
        "From",
        "Date",
        "To",
        "Cc",
        "Subject",
        "In-Reply-To",
        "References",
    ];
    assert_eq!(inside.len(), names.len(), "{inside:?}");
    for name in names {
        let outside = values(&envelope, name);
        assert_eq!(outside.len(), 1, "{name}");
        let expected = format!("{name}: {}", outside[0]);
        assert!(inside.contains(&expected), "{expected} in {inside:?}");
    }
    assert!(inside.contains(&"Subject: [...]".to_owned()));
}

#[test]
fn the_message_around_is_read_as_encrypted() {
    let sealed = "-----BEGIN PGP MESSAGE-----\r\n\r\nabc=\r\n-----END PGP MESSAGE-----\r\n";
    let envelope = OutgoingMessage {
        key: Some(vec![7; 900]),
        ..secret().envelope()
    };

    let raw = build_encrypted(&envelope, sealed.into()).unwrap();

    let text = String::from_utf8(raw.clone()).unwrap();
    assert!(text.lines().all(|line| line.len() <= 200), "{text}");
    for hidden in ["eve@", "rows.csv", "noon", "Зарплата"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    let content = encrypted_content(&raw).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(content).unwrap().trim_end(),
        sealed.trim_end()
    );
    let message = parse(&raw);
    assert_eq!(message.encryption, Some(Encryption::NoKey));
    assert_eq!(message.subject.as_deref(), Some("[...]"));
    assert_eq!(message.message_id.as_deref(), Some("new-1@pulse.example"));
    assert_eq!(message.in_reply_to.as_deref(), Some("e1@pulse.example"));
    let sent = message.headers.autocrypt.unwrap();
    assert_eq!(sent.key, [7; 900]);
    assert!(!sent.asks, "nobody is asked to encrypt");
}

/// What the message around must agree with.
#[test]
fn the_header_inside_is_read() {
    let raw = build_content(&secret()).unwrap();
    let header = parse_content(&raw).unwrap().header;
    let address = |text: &str| EmailAddress::parse(text).unwrap();
    assert!(header.from == Some(address("me@pulse.example")));
    let readers = ["anna@pulse.example", "ben@pulse.example"].map(address);
    assert!(
        header.readers == Some(readers.to_vec()),
        "and no hidden copy"
    );
    assert!(header.complete, "Pulse writes the whole header");
    assert_eq!(header.in_reply_to.as_deref(), Some("e1@pulse.example"));

    let without = parse_content(b"Subject: Hi\r\n\r\nAt noon").unwrap().header;
    assert!(without == pulse_core::model::ProtectedHeader::default());
}

/// A program that shows the server less than the reader says so in
/// `HP-Outer`: that, and no more, has to stand outside.
#[test]
fn what_was_hidden_outside_is_known() {
    let hidden = "From: Anna <anna@pulse.example>\r\nTo: me@pulse.example, ben@pulse.example\r\n\
         In-Reply-To: <q1@pulse.example>\r\nHP-Outer: From: anna@pulse.example\r\n\
         HP-Outer: To: me@pulse.example,\r\n ben@pulse.example\r\n\
         HP-Outer: References: <r1@pulse.example>\r\n\r\nAt noon";
    let header = parse_content(hidden.as_bytes()).unwrap().header;
    assert_eq!(header.readers.map(|readers| readers.len()), Some(2));
    assert_eq!(header.in_reply_to, None, "not outside");
    assert_eq!(header.thread.as_deref(), Some("r1@pulse.example"));
    assert!(header.complete);

    let nobody = b"To: undisclosed-recipients:;\r\n\r\nAt noon";
    let header = parse_content(nobody).unwrap().header;
    assert_eq!(header.readers.map(|readers| readers.len()), Some(0));
    assert!(!header.complete, "it does not say so");
    let whole = b"Content-Type: text/plain; hp=\"cipher\"\r\n\r\nAt noon";
    assert!(parse_content(whole).unwrap().header.complete);

    let only_subject = b"To: me@pulse.example\r\nHP-Outer: Subject: ...\r\n\r\nAt noon";
    let header = parse_content(only_subject).unwrap().header;
    assert_eq!(header.readers.map(|readers| readers.len()), Some(1));
    assert!(!header.complete, "a list without a sender is not whole");
}
