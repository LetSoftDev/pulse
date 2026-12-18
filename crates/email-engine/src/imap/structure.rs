//! `BODYSTRUCTURE` into the parts a header-only message lists.

use async_imap::imap_proto::{
    BodyContentCommon, BodyContentSinglePart, BodyParams, BodyStructure, ContentEncoding,
};
use pulse_core::model::RemotePart;

use super::depth::MAX_PAREN_DEPTH;

/// The most parts listed for one message. Real mail has a handful; the
/// rest of a hostile list is dropped.
const MAX_PARTS: usize = 256;

/// The longest type, parameter or file name kept, in bytes. Longer values
/// are dropped (a type falls back to `application/octet-stream`).
const MAX_FIELD_BYTES: usize = 255;

/// The leaf parts of `structure`, numbered as IMAP does: `1` for a
/// single-part message, `1`, `2`, `2.1`… inside multiparts. A
/// `message/rfc822` part is one leaf. Bounded whatever the server sends:
/// at most [`MAX_PARTS`] parts, none nested deeper than the nesting guard
/// allows ([`MAX_PAREN_DEPTH`]), no field over [`MAX_FIELD_BYTES`].
pub(crate) fn parts_of(structure: &BodyStructure<'_>) -> Vec<RemotePart> {
    let mut parts = Vec::new();
    collect(structure, "", 0, &mut parts);
    parts
}

fn collect(structure: &BodyStructure<'_>, path: &str, depth: u32, parts: &mut Vec<RemotePart>) {
    if depth > MAX_PAREN_DEPTH || parts.len() >= MAX_PARTS {
        return;
    }
    match structure {
        BodyStructure::Multipart { bodies, .. } => {
            for (index, body) in bodies.iter().enumerate() {
                let child = if path.is_empty() {
                    (index + 1).to_string()
                } else {
                    format!("{path}.{}", index + 1)
                };
                collect(body, &child, depth + 1, parts);
            }
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => {
            let path = if path.is_empty() { "1" } else { path };
            parts.push(leaf(path, common, other));
        }
    }
}

/// A parameter's value, by case-insensitive name.
fn param(params: &BodyParams<'_>, name: &str) -> Option<String> {
    params
        .as_ref()?
        .iter()
        .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then(|| bounded(value)))
        .flatten()
}

/// `text`, unless it is longer than [`MAX_FIELD_BYTES`].
fn bounded(text: &str) -> Option<String> {
    (text.len() <= MAX_FIELD_BYTES).then(|| text.to_owned())
}

fn leaf(
    path: &str,
    common: &BodyContentCommon<'_>,
    other: &BodyContentSinglePart<'_>,
) -> RemotePart {
    let disposition = common.disposition.as_ref();
    let mime_type = format!("{}/{}", common.ty.ty, common.ty.subtype);
    RemotePart {
        path: path.to_owned(),
        mime_type: bounded(&mime_type).map_or_else(
            || "application/octet-stream".into(),
            |ty| ty.to_ascii_lowercase(),
        ),
        size: other.octets,
        disposition: disposition
            .and_then(|disposition| bounded(&disposition.ty))
            .map(|ty| ty.to_ascii_lowercase()),
        file_name: disposition
            .and_then(|disposition| param(&disposition.params, "filename"))
            .or_else(|| param(&common.ty.params, "name")),
        encoding: match &other.transfer_encoding {
            ContentEncoding::SevenBit => "7bit".into(),
            ContentEncoding::EightBit => "8bit".into(),
            ContentEncoding::Binary => "binary".into(),
            ContentEncoding::Base64 => "base64".into(),
            ContentEncoding::QuotedPrintable => "quoted-printable".into(),
            // An unknown encoding cannot be decoded: kept as opaque bytes.
            ContentEncoding::Other(other) => {
                bounded(other).map_or_else(|| "binary".into(), |name| name.to_ascii_lowercase())
            }
        },
        charset: param(&common.ty.params, "charset"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::imap_proto::{AttributeValue, Response};

    /// Parses a `BODYSTRUCTURE` the way async-imap receives it.
    fn parts(bodystructure: &str) -> Vec<RemotePart> {
        let line = format!("* 1 FETCH (BODYSTRUCTURE {bodystructure})\r\n");
        let (_, response) = Response::parse(line.as_bytes()).unwrap();
        let Response::Fetch(_, attributes) = response else {
            panic!("not a FETCH");
        };
        let Some(AttributeValue::BodyStructure(structure)) = attributes.first() else {
            panic!("no BODYSTRUCTURE");
        };
        parts_of(structure)
    }

    #[test]
    fn a_single_part_message_is_part_1() {
        let parts = parts(r#"("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 120 4)"#);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, "1");
        assert_eq!(parts[0].mime_type, "text/plain");
        assert_eq!(parts[0].charset.as_deref(), Some("UTF-8"));
        assert_eq!(parts[0].size, 120);
    }

    #[test]
    fn nested_multiparts_are_numbered_and_attachments_named() {
        let parts = parts(concat!(
            r#"((("TEXT" "PLAIN" ("CHARSET" "utf-8") NIL NIL "QUOTED-PRINTABLE" 10 1)"#,
            r#"("TEXT" "HTML" ("CHARSET" "utf-8") NIL NIL "7BIT" 20 1) "ALTERNATIVE")"#,
            r#"("APPLICATION" "PDF" ("NAME" "report.pdf") NIL NIL "BASE64" 3000 NIL"#,
            r#" ("ATTACHMENT" ("FILENAME" "report.pdf")) NIL) "MIXED")"#,
        ));
        let summary: Vec<(&str, &str, &str)> = parts
            .iter()
            .map(|part| {
                (
                    part.path.as_str(),
                    part.mime_type.as_str(),
                    part.encoding.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("1.1", "text/plain", "quoted-printable"),
                ("1.2", "text/html", "7bit"),
                ("2", "application/pdf", "base64"),
            ]
        );
        assert_eq!(parts[2].disposition.as_deref(), Some("attachment"));
        assert_eq!(parts[2].file_name.as_deref(), Some("report.pdf"));
    }

    /// A hostile structure cannot make the list unbounded: at most
    /// `MAX_PARTS` parts, nothing nested deeper than the nesting guard
    /// lets through, and no field longer than `MAX_FIELD_BYTES`.
    #[test]
    fn hostile_structures_are_bounded() {
        let leaf = r#"("TEXT" "PLAIN" NIL NIL NIL "7BIT" 1 1)"#;
        let many = format!("({} \"MIXED\")", leaf.repeat(MAX_PARTS + 50));
        assert_eq!(parts(&many).len(), MAX_PARTS);

        let levels = MAX_PAREN_DEPTH as usize + 5;
        let deep = format!(
            "{}{leaf}{}",
            "(".repeat(levels),
            " \"MIXED\")".repeat(levels)
        );
        assert!(parts(&deep).is_empty());

        let long = "x".repeat(MAX_FIELD_BYTES + 1);
        let named = format!(
            r#"("APPLICATION" "{long}" ("NAME" "{long}" "CHARSET" "{long}") NIL NIL "{long}" 9 NIL ("{long}" ("FILENAME" "{long}")) NIL)"#
        );
        let part = &parts(&named)[0];
        assert_eq!(part.mime_type, "application/octet-stream");
        assert_eq!(part.encoding, "binary");
        assert_eq!(part.disposition, None);
        assert_eq!(part.file_name, None);
        assert_eq!(part.charset, None);
    }
}
