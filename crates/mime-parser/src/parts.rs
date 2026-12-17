//! MIME parts: IMAP part numbers, the attachment list and attachment
//! content.

use std::collections::HashMap;

use mail_parser::{Message, MessagePart, PartFlags, PartId, PartKind, PartRole};
use pulse_core::model::AttachmentMeta;

use crate::file_name::safe_file_name;

/// Parts nested deeper than this get no part number, so they are not
/// listed. Real mail nests a few levels, and the parser opens at most
/// [`MAX_DEPTH`](crate::parser::MAX_DEPTH) containers; this bound keeps
/// the numbering safe on its own.
pub(crate) const MAX_PART_DEPTH: usize = 32;

/// The IMAP part number (RFC 3501 §6.4.5, `BODY[2.1]`) of the parts of the
/// message itself, by part id. Numbers come from walking the tree from the
/// root, with a list of pending multiparts rather than recursion, so no
/// message can exhaust the stack. Parts deeper than [`MAX_PART_DEPTH`] get
/// no number. Parts inside an attached message are not numbered: that
/// message is one attachment.
pub(crate) fn part_numbers(message: &Message<'_>) -> HashMap<PartId, String> {
    let mut numbers = HashMap::new();
    let root = message.root().root_part();
    if !matches!(root.kind(), PartKind::Multipart) {
        // A single-part message has one body part, number 1.
        numbers.insert(root.id(), "1".to_owned());
        return numbers;
    }
    // Multiparts still to number: the multipart, the number prefix of its
    // children, and the depth of its children.
    let mut pending = vec![(root, String::new(), 1)];
    while let Some((multipart, prefix, depth)) = pending.pop() {
        for (position, child) in multipart.children().enumerate() {
            let number = format!("{prefix}{}", position + 1);
            if matches!(child.kind(), PartKind::Multipart) && depth < MAX_PART_DEPTH {
                pending.push((child, format!("{number}."), depth + 1));
            }
            numbers.insert(child.id(), number);
        }
    }
    numbers
}

/// The attachments to show: every part offered as an attachment, and the
/// images, audio and video shown inline in the body (a photo pasted into
/// a mail is still a file to the chat), except images the HTML shows
/// through `cid:` (signature logos and the like belong to the HTML view).
/// A part where the parser stopped at a limit holds unparsed structure,
/// not a file, and is not listed.
pub(crate) fn attachments(message: &Message<'_>) -> Vec<AttachmentMeta> {
    let numbers = part_numbers(message);
    let html = html_bodies(message);
    let shown_inline = content_id_references(&html);
    message
        .root()
        .parts()
        .filter(|part| matches!(part.role(), PartRole::Attachment | PartRole::MediaBody))
        .filter(|part| !part.flags().contains(PartFlags::LIMIT_REACHED))
        .filter_map(|part| {
            if part
                .content_id()
                .is_some_and(|id| shown_inline.contains(&id))
            {
                return None;
            }
            Some(AttachmentMeta {
                part_path: numbers.get(&part.id())?.clone(),
                file_name: file_name(part),
                mime_type: mime_type(part),
                size: part.decoded_len() as u64,
            })
        })
        .collect()
}

/// The decoded bytes of the part numbered `number`, if there is one.
pub(crate) fn part_content(message: &Message<'_>, number: &str) -> Option<Vec<u8>> {
    let (&id, _) = part_numbers(message)
        .iter()
        .find(|(_, candidate)| candidate.as_str() == number)?;
    let part = message.part(id)?;
    match part.kind() {
        PartKind::Multipart => None,
        _ => Some(part.decoded().into_owned()),
    }
}

fn html_bodies(message: &Message<'_>) -> String {
    message
        .root()
        .html_body()
        .filter(|part| matches!(part.kind(), PartKind::Html))
        .filter_map(|part| part.text())
        .collect()
}

/// Every Content-ID that `html` refers to as `cid:<id>` (the scheme in any
/// case), whole: `cid:logo2` refers to `logo2`, not to `logo`.
fn content_id_references(html: &str) -> Vec<&str> {
    let lowercase = html.to_ascii_lowercase();
    lowercase
        .match_indices("cid:")
        .map(|(start, _)| {
            let id = &html[start + 4..];
            let end = id
                .find(|c: char| matches!(c, '"' | '\'' | ')' | '>' | '<') || c.is_whitespace())
                .unwrap_or(id.len());
            &id[..end]
        })
        .collect()
}

fn file_name(part: MessagePart<'_>) -> String {
    let fallback = if is_attached_message(part) {
        "message.eml"
    } else {
        "attachment"
    };
    safe_file_name(part.attachment_name(), fallback)
}

/// `type/subtype`, lowercase; `message/rfc822` for an attached message
/// and `application/octet-stream` when the part does not say.
fn mime_type(part: MessagePart<'_>) -> String {
    if is_attached_message(part) {
        return "message/rfc822".to_owned();
    }
    part.content_type().map_or_else(
        || "application/octet-stream".to_owned(),
        |content_type| match content_type.subtype() {
            Some(subtype) => format!("{}/{subtype}", content_type.ctype()).to_lowercase(),
            None => content_type.ctype().to_lowercase(),
        },
    )
}

/// An attached message, parsed or (when transfer-encoded) kept opaque.
fn is_attached_message(part: MessagePart<'_>) -> bool {
    matches!(part.kind(), PartKind::Message(_))
        || part.is_content_type("message", "rfc822")
        || part.is_content_type("message", "global")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NESTED: &str = "From: a@pulse.example\r\nContent-Type: multipart/mixed; boundary=XX\r\n\r\n\
        --XX\r\nContent-Type: multipart/alternative; boundary=YY\r\n\r\n\
        --YY\r\nContent-Type: text/plain\r\n\r\nHi\r\n\
        --YY\r\nContent-Type: text/html\r\n\r\n<p>Hi<img src=\"cid:logo@pulse.example\"></p>\r\n--YY--\r\n\
        --XX\r\nContent-Type: image/png\r\nContent-ID: <logo@pulse.example>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw==\r\n\
        --XX\r\nContent-Type: Application/PDF; name=\"../plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n\
        --XX\r\nContent-Type: message/rfc822\r\n\r\nFrom: b@pulse.example\r\nSubject: inner\r\n\r\ninner\r\n--XX--\r\n";

    fn parse(raw: &str) -> Message<'_> {
        crate::parser::parse(raw.as_bytes()).unwrap()
    }

    /// Part numbers in document order (part ids), `-` for none.
    fn numbers_in_order(message: &Message<'_>) -> Vec<String> {
        let numbers = part_numbers(message);
        message
            .root()
            .parts()
            .map(|part| numbers.get(&part.id()).cloned().unwrap_or("-".to_owned()))
            .collect()
    }

    #[test]
    fn parts_are_numbered_like_imap() {
        let numbers = numbers_in_order(&parse(NESTED));
        assert_eq!(numbers, ["-", "1", "1.1", "1.2", "2", "3", "4"]);
        let single = numbers_in_order(&parse("From: a@pulse.example\r\n\r\nHi"));
        assert_eq!(single, ["1"]);
    }

    #[test]
    fn attachments_skip_inline_images_and_name_everything_safely() {
        let found = attachments(&parse(NESTED));
        let summary: Vec<_> = found
            .iter()
            .map(|a| {
                (
                    a.part_path.as_str(),
                    a.file_name.as_str(),
                    a.mime_type.as_str(),
                    a.size,
                )
            })
            .collect();
        assert_eq!(summary[0], ("3", "plan.pdf", "application/pdf", 5));
        assert_eq!(summary[1].0, "4");
        assert_eq!(summary[1].1, "message.eml");
        assert_eq!(summary[1].2, "message/rfc822");
        assert_eq!(summary.len(), 2);
    }

    /// `depth` multiparts, each the only child of the one above, with a
    /// PDF at the bottom.
    fn nested(depth: usize) -> String {
        let mut raw = String::from("From: a@pulse.example\r\n");
        for level in 0..depth {
            raw.push_str(&format!(
                "Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n"
            ));
        }
        raw.push_str("Content-Type: application/pdf\r\n\r\n%PDF\r\n");
        for level in (0..depth).rev() {
            raw.push_str(&format!("--b{level}--\r\n"));
        }
        raw
    }

    /// The parser opens fewer levels than [`MAX_PART_DEPTH`]; numbering
    /// must stay bounded on its own, so this parses with a higher limit.
    #[test]
    fn parts_deeper_than_the_limit_get_no_number() {
        let parser = mail_parser::MessageParser::new().max_depth(10 * MAX_PART_DEPTH);
        let shallow = nested(MAX_PART_DEPTH - 1);
        let found = attachments(&parser.parse(&shallow).unwrap());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].part_path.split('.').count(), MAX_PART_DEPTH - 1);

        let deep = nested(MAX_PART_DEPTH + 1);
        let message = parser.parse(&deep).unwrap();
        assert!(attachments(&message).is_empty());
        let numbered = part_numbers(&message).len();
        assert_eq!(numbered, MAX_PART_DEPTH);
    }

    /// Below the parser's depth limit the PDF is listed; beyond it, the
    /// container the parser left unopened is not listed as a file.
    #[test]
    fn containers_the_parser_did_not_open_are_not_listed() {
        let found = attachments(&parse(&nested(crate::parser::MAX_DEPTH - 2)));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].mime_type, "application/pdf");
        assert!(attachments(&parse(&nested(crate::parser::MAX_DEPTH))).is_empty());
    }

    /// `cid:logo` must not hide an attachment whose Content-ID is only
    /// a prefix or an extension of it.
    #[test]
    fn content_ids_must_match_exactly() {
        let raw = "From: a@pulse.example\r\nContent-Type: multipart/related; boundary=XX\r\n\r\n\
            --XX\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:logo2\"><img src='CID:part'>\r\n\
            --XX\r\nContent-Type: image/png\r\nContent-ID: <logo>\r\n\r\nx\r\n\
            --XX\r\nContent-Type: image/png\r\nContent-ID: <logo2>\r\n\r\nx\r\n\
            --XX\r\nContent-Type: image/png\r\nContent-ID: <part>\r\n\r\nx\r\n--XX--\r\n";
        let paths: Vec<_> = attachments(&parse(raw))
            .into_iter()
            .map(|a| a.part_path)
            .collect();
        assert_eq!(paths, ["2"]);
    }

    #[test]
    fn content_is_found_by_part_number() {
        let message = parse(NESTED);
        assert_eq!(part_content(&message, "3").unwrap(), b"Hello");
        let inner = part_content(&message, "4").unwrap();
        assert!(String::from_utf8(inner).unwrap().contains("Subject: inner"));
        assert_eq!(
            part_content(&message, "1"),
            None,
            "a multipart has no content"
        );
        assert_eq!(part_content(&message, "9"), None);
    }
}
