//! Messages the server sent as a header and a part list only
//! ([`PartialMessage`]): too large to fetch whole (spec §4).
//!
//! The parts are written into a small synthetic message, the header plus
//! one `multipart/mixed` with the fetched text part and an empty part for
//! each attachment, and that goes through [`parse_message`]: decoding,
//! quote splitting, caps and file-name cleaning stay in one place. The
//! values come from the server, so each is checked before it is written
//! into a header line.

use pulse_core::model::{AttachmentMeta, Encryption, IncomingMessage, PartialMessage, RemotePart};

use crate::MimeError;
use crate::encrypted::is_encrypted;
use crate::parse::parse_message;
use crate::parser::parse;

/// Transfer encodings the synthetic part may declare. Anything else is
/// not decodable, and the text part is then left out.
const ENCODINGS: [&str; 5] = ["7bit", "8bit", "binary", "base64", "quoted-printable"];

/// Parses `partial` into a message with `partial = true`. The attachments
/// carry the server's part numbers, and sizes that follow from the server's. An encrypted message has none:
/// its parts are the envelope, not files.
pub fn parse_partial_message(partial: &PartialMessage) -> Result<IncomingMessage, MimeError> {
    let (synthetic, listed) = synthesize(partial);
    let mut message = parse_message(&synthetic, partial.fallback_date)?;
    message.attachments = message
        .attachments
        .into_iter()
        .filter_map(|meta| {
            let index: usize = meta.part_path.parse().ok()?;
            let part = listed.get(index.checked_sub(1)?)?;
            Some(AttachmentMeta {
                part_path: part.path.clone(),
                size: file_size(part),
                ..meta
            })
        })
        .collect();
    message.partial = true;
    if is_encrypted(&parse(&partial.header)?) {
        message.encryption = Some(Encryption::NotLoaded);
        message.body_text.clear();
        message.attachments.clear();
    }
    Ok(message)
}

/// How large the file in `part` is. In base64 a line of 76 characters and its
/// line break, 78 bytes, hold 57 bytes of the file: right to a few bytes, as
/// the end of the file is not known before it is fetched.
fn file_size(part: &RemotePart) -> u64 {
    let sent = u64::from(part.size);
    if part.encoding == "base64" {
        sent * 57 / 78
    } else {
        sent
    }
}

/// The synthetic message, and the server parts in the order the synthetic
/// one numbers them (`1`, `2`, …).
fn synthesize(partial: &PartialMessage) -> (Vec<u8>, Vec<&RemotePart>) {
    let text = partial.text.as_ref().and_then(|(path, body)| {
        let part = partial.parts.iter().find(|part| &part.path == path)?;
        ENCODINGS
            .contains(&part.encoding.as_str())
            .then_some((part, body.as_slice()))
    });
    let boundary = boundary_for(text.map_or(&[][..], |(_, body)| body));
    let mut out = header_without_content_fields(&partial.header);
    out.extend_from_slice(b"MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(b"\"\r\n\r\n");
    let mut listed = Vec::new();
    if let Some((part, body)) = text {
        open_part(&mut out, &boundary, part, true);
        out.extend_from_slice(body);
        out.extend_from_slice(b"\r\n");
        listed.push(part);
    }
    for part in partial.parts.iter().filter(|part| is_attachment(part)) {
        open_part(&mut out, &boundary, part, false);
        listed.push(part);
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (out, listed)
}

/// Text parts shown inline are alternative bodies, not files; but for an
/// invitation, which stands among the bodies and is none.
fn is_attachment(part: &RemotePart) -> bool {
    let text = part.mime_type.starts_with("text/") && part.mime_type != "text/calendar";
    !text || part.disposition.as_deref() == Some("attachment")
}

/// `--boundary` and the part's header. `with_body`: declare the transfer
/// encoding and charset (only the fetched text part has a body).
fn open_part(out: &mut Vec<u8>, boundary: &str, part: &RemotePart, with_body: bool) {
    let mime_type = if is_token_pair(&part.mime_type) {
        part.mime_type.as_str()
    } else {
        "application/octet-stream"
    };
    let mut header = format!("--{boundary}\r\nContent-Type: {mime_type}");
    if with_body && let Some(charset) = part.charset.as_deref().filter(|c| is_token(c)) {
        header.push_str(&format!("; charset=\"{charset}\""));
    }
    let name = part.file_name.as_deref().filter(|name| is_quotable(name));
    if let Some(name) = name {
        header.push_str(&format!("; name=\"{name}\""));
    }
    // The fetched text part is the body; every other part is a file.
    let disposition = match part.disposition.as_deref() {
        _ if with_body => "inline",
        Some("inline") => "inline",
        _ => "attachment",
    };
    header.push_str(&format!("\r\nContent-Disposition: {disposition}"));
    if let Some(name) = name {
        header.push_str(&format!("; filename=\"{name}\""));
    }
    if with_body {
        header.push_str(&format!("\r\nContent-Transfer-Encoding: {}", part.encoding));
    }
    header.push_str("\r\n\r\n");
    out.extend_from_slice(header.as_bytes());
}

/// The header lines except `Content-Type`, `Content-Transfer-Encoding` and
/// `MIME-Version` (with their folded continuation lines), which the
/// synthetic message replaces. Ends without the blank line.
fn header_without_content_fields(header: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(header.len());
    let mut skipping = false;
    for line in header.split_inclusive(|byte| *byte == b'\n') {
        let blank = line == b"\r\n" || line == b"\n";
        if blank {
            break;
        }
        let continuation = line
            .first()
            .is_some_and(|byte| *byte == b' ' || *byte == b'\t');
        if !continuation {
            let name = line.split(|byte| *byte == b':').next().unwrap_or_default();
            skipping = [
                b"content-type".as_slice(),
                b"content-transfer-encoding",
                b"mime-version",
            ]
            .iter()
            .any(|field| name.trim_ascii().eq_ignore_ascii_case(field));
        }
        if !skipping {
            out.extend_from_slice(line);
            if !line.ends_with(b"\n") {
                out.extend_from_slice(b"\r\n");
            }
        }
    }
    out
}

/// A boundary that does not occur in `body`.
fn boundary_for(body: &[u8]) -> String {
    (0u32..)
        .map(|n| format!("=_pulse_partial_{n}"))
        .find(|candidate| {
            !body
                .windows(candidate.len())
                .any(|window| window == candidate.as_bytes())
        })
        .unwrap_or_default()
}

/// An RFC 2045 token (`charset` values).
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`{|}~".contains(&byte))
}

/// `type/subtype`, both tokens.
fn is_token_pair(text: &str) -> bool {
    text.split_once('/')
        .is_some_and(|(ty, subtype)| is_token(ty) && is_token(subtype))
}

/// Safe inside a quoted header parameter: no quote, backslash or control
/// character. Non-ASCII names are left out (they arrive RFC 2047-encoded
/// when the sender followed the standards).
fn is_quotable(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| (0x20..0x7f).contains(&byte) && byte != b'"' && byte != b'\\')
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::Timestamp;

    fn part(path: &str, mime_type: &str, size: u32) -> RemotePart {
        RemotePart {
            path: path.into(),
            mime_type: mime_type.into(),
            size,
            disposition: None,
            file_name: None,
            encoding: "7bit".into(),
            charset: None,
        }
    }

    const HEADER: &[u8] = b"From: Anna <anna@pulse.example>\r\nTo: me@pulse.example\r\n\
Subject: Photos\r\nMessage-ID: <big-1@pulse.example>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed;\r\n boundary=\"outer\"\r\n\r\n";

    #[test]
    fn text_part_becomes_the_body_and_the_rest_attachments() {
        let mut text = part("1.1", "text/plain", 40);
        text.charset = Some("koi8-r".into());
        text.encoding = "base64".into();
        let mut photo = part("2", "image/jpeg", 40_000_000);
        photo.disposition = Some("attachment".into());
        photo.file_name = Some("=?UTF-8?B?0J7RgtGH0ZHRgi5qcGc=?=".into());
        let partial = PartialMessage {
            header: HEADER.to_vec(),
            parts: vec![text, part("1.2", "text/html", 90), photo],
            // "Привет" in KOI8-R, base64.
            text: Some(("1.1".into(), b"8NLJ18XU\r\n".to_vec())),
            fallback_date: Timestamp::from_millis(0),
        };
        let message = parse_partial_message(&partial).unwrap();
        assert!(message.partial);
        assert_eq!(message.body_text, "Привет");
        assert_eq!(message.body_html, None);
        assert_eq!(message.subject.as_deref(), Some("Photos"));
        assert_eq!(message.attachments.len(), 1);
        let photo = &message.attachments[0];
        assert_eq!(photo.part_path, "2");
        assert_eq!(photo.size, 40_000_000);
        assert_eq!(photo.file_name, "Отчёт.jpg");
    }

    /// Outlook puts it next to the text, without a name.
    #[test]
    fn an_invitation_among_the_bodies_is_a_file() {
        let partial = PartialMessage {
            header: HEADER.to_vec(),
            parts: vec![
                part("1.1", "text/plain", 40),
                part("1.2", "text/calendar", 900),
                part("2", "application/pdf", 40_000_000),
            ],
            text: Some(("1.1".into(), b"Hi\r\n".to_vec())),
            fallback_date: Timestamp::from_millis(0),
        };
        let files = parse_partial_message(&partial).unwrap().attachments;
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].part_path, "1.2");
        assert!(files[0].is_invitation());
    }

    /// The server counts the bytes of a part as it is sent; the user sees
    /// how large the file is.
    #[test]
    fn a_base64_part_is_announced_with_the_size_of_its_file() {
        let sizes = |encoding: &str, size: u32| {
            let mut file = part("2", "application/pdf", size);
            file.disposition = Some("attachment".into());
            file.encoding = encoding.into();
            let partial = PartialMessage {
                header: HEADER.to_vec(),
                parts: vec![file],
                text: None,
                fallback_date: Timestamp::from_millis(0),
            };
            parse_partial_message(&partial).unwrap().attachments[0].size
        };
        // 15 MiB in lines of 76 characters.
        assert!(sizes("base64", 21_523_404).abs_diff(15 * 1024 * 1024) < 60);
        assert_eq!(sizes("base64", u32::MAX), 3_138_629_946);
        assert_eq!(sizes("7bit", 21_523_404), 21_523_404);
    }

    #[test]
    fn without_a_text_part_the_body_is_empty() {
        let partial = PartialMessage {
            header: HEADER.to_vec(),
            parts: vec![part("1", "text/plain", 50_000_000)],
            text: None,
            fallback_date: Timestamp::from_millis(0),
        };
        let message = parse_partial_message(&partial).unwrap();
        assert_eq!(message.body_text, "");
        assert!(message.attachments.is_empty());
    }

    #[test]
    fn hostile_part_fields_cannot_inject_headers() {
        let mut evil = part("2", "image/png\r\nBcc: x@pulse.example", 10);
        evil.file_name = Some("a\"\r\nContent-Type: text/html".into());
        evil.charset = Some("utf-8\"\r\n".into());
        let partial = PartialMessage {
            header: HEADER.to_vec(),
            parts: vec![evil],
            text: None,
            fallback_date: Timestamp::from_millis(0),
        };
        let message = parse_partial_message(&partial).unwrap();
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.attachments[0].mime_type, "application/octet-stream");
        assert!(message.cc.is_empty());
    }

    /// The two parts of its envelope are not files to download.
    #[test]
    fn a_large_encrypted_message_is_not_loaded() {
        let header = String::from_utf8(HEADER.to_vec()).unwrap().replace(
            "multipart/mixed;",
            "multipart/encrypted; protocol=\"application/pgp-encrypted\";",
        );
        let partial = PartialMessage {
            header: header.into_bytes(),
            parts: vec![
                part("1", "application/pgp-encrypted", 11),
                part("2", "application/octet-stream", 9_000_000),
            ],
            text: None,
            fallback_date: Timestamp::from_millis(0),
        };
        let message = parse_partial_message(&partial).unwrap();
        assert_eq!(message.encryption, Some(Encryption::NotLoaded));
        assert!(message.partial);
        assert!(message.attachments.is_empty());
        assert_eq!(message.subject.as_deref(), Some("Photos"));
    }

    #[test]
    fn a_header_without_a_sender_is_refused() {
        let partial = PartialMessage {
            header: b"Subject: x\r\n\r\n".to_vec(),
            parts: Vec::new(),
            text: None,
            fallback_date: Timestamp::from_millis(0),
        };
        assert!(parse_partial_message(&partial).is_err());
    }
}
