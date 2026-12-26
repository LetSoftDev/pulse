//! Mail encrypted with OpenPGP, as the codec sees it from outside.

#![allow(clippy::unwrap_used)]

use pulse_core::Timestamp;
use pulse_core::model::{Encryption, IncomingMessage};
use pulse_mime::{MimeError, attachment_content, encrypted_content, parse_content, parse_message};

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
    assert_eq!(message.headers.autocrypt_key.as_deref(), Some(&b"KEY"[..]));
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
    let content = parse_content(CONTENT.as_bytes()).unwrap();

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
        let content = parse_content(part.as_bytes()).unwrap();
        assert_eq!(content.body_text, "At noon");
        assert_eq!(content.subject, None);
    }
}

#[test]
fn a_message_encrypted_twice_says_so() {
    assert!(parse_content(RAW).unwrap().encryption.is_some());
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
