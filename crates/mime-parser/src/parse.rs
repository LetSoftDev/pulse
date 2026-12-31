//! Received mail → [`IncomingMessage`] (spec §3).

use mail_parser::{Message, MessagePart, PartFlags, PartKind};
use pulse_core::Timestamp;
use pulse_core::model::{DecryptedContent, Encryption, IncomingMessage, MessageContent};
use pulse_core::rules::normalize_message_id;

use crate::MimeError;
use crate::encrypted::is_encrypted;
use crate::headers::{date, header_facts, mailboxes, message_ids, sender};
use crate::html_limits::within_size;
use crate::html_quote::split_html_quote;
use crate::parser::parse;
use crate::parts::{attachments, part_content};
use crate::protected_header::protected_header;
use crate::quote::split_quote;
use crate::reaction::as_reaction;
use crate::text_cap::{BODY_CUT_MARKER, MAX_BODY_TEXT_BYTES, cut_to};

/// Parses `raw`. The Message-ID stays `None` when the header is missing:
/// the core derives its fallback id when filing (`fallback_message_id`).
/// An encrypted message has its header only, and says so (`encryption`).
/// `seen` is `false` and `location` `None`: only the sync engine knows them.
/// [`MimeError::TooLarge`] over [`MAX_MESSAGE_BYTES`](crate::MAX_MESSAGE_BYTES).
pub fn parse_message(raw: &[u8], fallback_date: Timestamp) -> Result<IncomingMessage, MimeError> {
    let message = parse(raw)?;
    let content = content(&message);
    Ok(IncomingMessage {
        message_id: message.message_id().and_then(normalize_message_id),
        in_reply_to: message_ids(message.in_reply_to()).into_iter().next(),
        references: message_ids(message.references()),
        from: sender(&message)?,
        to: mailboxes(message.to()),
        cc: mailboxes(message.cc()),
        // Only the sender's own copy has one (another client's Sent
        // copy); filing drops it from anyone else's mail.
        bcc: mailboxes(message.bcc()),
        date: date(&message, fallback_date),
        subject: content.subject,
        body_text: content.body_text,
        quoted_text: content.quoted_text,
        reaction: content.reaction,
        body_html: content.body_html,
        html_omitted: content.html_omitted,
        partial: false,
        encryption: content.encryption,
        content_digest: None,
        quotable: false,
        headers: header_facts(&message),
        seen: false,
        starred: false,
        attachments: content.attachments,
        location: None,
    })
}

/// What was encrypted, once it is decrypted: a MIME part of its own, read
/// apart from the message it came in (ADR 0025), whose header has to agree
/// with the one inside (ADR 0029).
///
/// # Errors
///
/// As [`parse_message`]; a missing sender is none.
pub fn parse_content(content_part: &[u8]) -> Result<DecryptedContent, MimeError> {
    let message = parse(content_part)?;
    Ok(DecryptedContent {
        content: content(&message),
        header: protected_header(&message),
    })
}

/// Everything `message` says, without who wrote it to whom.
fn content(message: &Message<'_>) -> MessageContent {
    let subject = message
        .subject()
        .map(str::trim)
        .filter(|subject| !subject.is_empty())
        .map(str::to_owned);
    // The parts of an encrypted message are its envelope, not files.
    let encryption = is_encrypted(message).then_some(Encryption::NoKey);
    let (plain, html) = match encryption {
        Some(_) => (None, None),
        None => bodies(message),
    };
    let (body_text, quoted_text) = match (plain, &html) {
        (Some(text), _) => split_quote(&text, subject.as_deref()),
        (None, Some(html)) => split_html_quote(html, subject.as_deref()),
        (None, None) => (String::new(), None),
    };
    let (body_text, quoted_text) = capped(body_text, quoted_text);
    // HTML too large to show is not kept; the UI offers the original.
    let body_html = html.as_deref().map(within_size);
    let html_omitted = matches!(body_html, Some(None));
    let body_html = body_html.flatten().map(|html| html.into_owned());
    let content = MessageContent {
        subject,
        body_text,
        quoted_text,
        reaction: None,
        body_html,
        html_omitted,
        attachments: match encryption {
            Some(_) => Vec::new(),
            None => attachments(message),
        },
        encryption,
        digest: None,
        quotable: false,
    };
    as_reaction(message, content)
}

/// The decoded content of the part numbered `part_path` (IMAP numbering,
/// as in [`AttachmentMeta::part_path`](pulse_core::model::AttachmentMeta)).
/// [`MimeError::TooLarge`] like [`parse_message`].
pub fn attachment_content(raw: &[u8], part_path: &str) -> Result<Vec<u8>, MimeError> {
    let message = parse(raw)?;
    part_content(&message, part_path).ok_or(MimeError::NoSuchPart)
}

/// The plain text body and the HTML body, if any; each joined from its
/// parts. The plain text has `\n` line endings.
fn bodies(message: &Message<'_>) -> (Option<String>, Option<String>) {
    let root = message.root();
    let plain: Vec<_> = root
        .text_body()
        .filter(|part| matches!(part.kind(), PartKind::Text) && opened(part))
        .filter_map(|part| part.text())
        .collect();
    let html: Vec<_> = root
        .html_body()
        .filter(|part| matches!(part.kind(), PartKind::Html) && opened(part))
        .filter_map(|part| part.text())
        .collect();
    // Mail on the wire uses CRLF; the chat and every rule after this
    // expect plain `\n`.
    let plain = (!plain.is_empty()).then(|| plain.join("\n").replace("\r\n", "\n"));
    let html = (!html.is_empty()).then(|| html.join("\n"));
    (plain, html)
}

/// Whether the parser read the part. Past its limits it keeps a part's
/// raw bytes, MIME headers and boundaries included, which must not become
/// body text.
pub(crate) fn opened(part: &MessagePart<'_>) -> bool {
    !part.flags().contains(PartFlags::LIMIT_REACHED)
}

/// The body and quote, at most [`MAX_BODY_TEXT_BYTES`] together: the end
/// is cut (the quote first) and the cut marked.
fn capped(mut body: String, quote: Option<String>) -> (String, Option<String>) {
    if cut_to(&mut body, MAX_BODY_TEXT_BYTES) {
        body.push_str(BODY_CUT_MARKER);
        return (body, None);
    }
    let quote = quote.map(|mut quote| {
        if cut_to(&mut quote, MAX_BODY_TEXT_BYTES - body.len()) {
            quote.push_str(BODY_CUT_MARKER);
        }
        quote
    });
    (body, quote)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every body is capped, plain text and converted HTML alike, and the
    /// cut is marked.
    #[test]
    fn huge_bodies_are_cut_and_marked() {
        let header = "From: anna@pulse.example\r\n";
        let plain = format!("{header}\r\n{}", "слово ".repeat(MAX_BODY_TEXT_BYTES / 4));
        let html = format!(
            "{header}Content-Type: text/html\r\n\r\n{}",
            "<p>word</p>".repeat(MAX_BODY_TEXT_BYTES / 4)
        );
        for raw in [plain, html] {
            let message = parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap();
            let body = &message.body_text;
            assert!(
                body.ends_with(BODY_CUT_MARKER),
                "{}",
                &body[body.len() - 20..]
            );
            assert!(body.len() <= MAX_BODY_TEXT_BYTES + BODY_CUT_MARKER.len());
        }
    }

    #[test]
    fn a_cut_quote_carries_the_marker() {
        let quote = "> old\n".repeat(MAX_BODY_TEXT_BYTES / 4);
        let raw = format!("From: anna@pulse.example\r\n\r\nNew\n\nOn Mon, Anna wrote:\n{quote}");
        let message = parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert_eq!(message.body_text, "New");
        let quoted = message.quoted_text.unwrap();
        assert!(quoted.ends_with(BODY_CUT_MARKER));
        assert!(quoted.len() <= MAX_BODY_TEXT_BYTES + BODY_CUT_MARKER.len());
    }

    /// `levels` multiparts, one inside the other, with a text part at the
    /// bottom.
    fn nested(levels: usize) -> String {
        let mut raw = String::from("From: anna@pulse.example\r\n");
        for level in 0..levels {
            raw.push_str(&format!(
                "Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n"
            ));
        }
        raw.push_str("Content-Type: text/plain\r\n\r\ndeep text\r\n");
        for level in (0..levels).rev() {
            raw.push_str(&format!("--b{level}--\r\n"));
        }
        raw
    }

    /// Text parts nested deeper than the parser reads are dropped.
    #[test]
    fn text_past_the_depth_limit_is_dropped() {
        let parse = |raw: String| parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert_eq!(parse(nested(4)).body_text, "deep text");
        assert_eq!(parse(nested(2 * crate::parser::MAX_DEPTH)).body_text, "");
    }

    /// At the part limit the parser gives the open part the rest of the
    /// message, raw: boundaries and MIME headers. That part is left out of
    /// the body.
    #[test]
    fn raw_mime_past_the_part_limit_is_not_body_text() {
        let mut raw = String::from(
            "From: anna@pulse.example\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n",
        );
        for part in 0..crate::parser::MAX_PARTS + 10 {
            raw.push_str(&format!(
                "--b\r\nContent-Type: text/plain\r\n\r\np{part}\r\n"
            ));
        }
        raw.push_str("--b--\r\n");
        let message = parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert!(message.body_text.starts_with("p0\np1\n"));
        assert!(!message.body_text.contains("--b"), "raw MIME in the body");
        assert!(!message.body_text.contains("Content-Type"));
    }

    /// HTML too large to keep is dropped and flagged, and the text is still
    /// made from it; `data:` images do not count and are not kept.
    #[test]
    fn html_too_large_to_keep_is_flagged() {
        let header = "From: anna@pulse.example\r\nContent-Type: text/html\r\n\r\n";
        let image = format!(
            "<img src=\"data:image/png;base64,{}\">",
            "A".repeat(3 << 20)
        );
        let kept = format!("{header}<p>Hi</p>{image}");
        let message = parse_message(kept.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert_eq!(
            message.body_html.as_deref(),
            Some("<p>Hi</p><img src=\"\">")
        );
        assert!(!message.html_omitted);

        let words = "<p>word</p>".repeat(crate::MAX_HTML_BYTES / 11 + 1);
        let huge = format!("{header}{words}");
        let message = parse_message(huge.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert_eq!(message.body_html, None);
        assert!(message.html_omitted);
        assert!(message.body_text.starts_with("word\nword"));
    }

    /// An HTML-only mail whose HTML made `html2text` write 204 MB of text
    /// is stored as at most 1 MiB, quickly.
    #[test]
    fn deep_html_mail_gives_a_bounded_body() {
        let mut html = "<ul>".repeat(500);
        while html.len() < 500 * 1024 {
            html.push_str("<li>x");
        }
        let raw = format!("From: anna@pulse.example\r\nContent-Type: text/html\r\n\r\n{html}");
        let started = std::time::Instant::now();
        let message = parse_message(raw.as_bytes(), Timestamp::from_millis(0)).unwrap();
        assert!(message.body_text.len() <= MAX_BODY_TEXT_BYTES + BODY_CUT_MARKER.len());
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    #[test]
    fn line_endings_become_newlines() {
        let raw = b"From: anna@pulse.example\r\nTo: me@pulse.example\r\n\r\nOne\r\nTwo\r\n";
        let message = parse_message(raw, Timestamp::from_millis(0)).unwrap();
        assert_eq!(message.body_text, "One\nTwo");
    }
}
