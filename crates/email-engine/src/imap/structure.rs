//! `BODYSTRUCTURE` into the parts a header-only message lists.

use async_imap::imap_proto::{
    BodyContentCommon, BodyContentSinglePart, BodyParams, BodyStructure, ContentEncoding,
};
use pulse_core::model::RemotePart;

/// The leaf parts of `structure`, numbered as IMAP does: `1` for a
/// single-part message, `1`, `2`, `2.1`… inside multiparts. A
/// `message/rfc822` part is one leaf.
pub(crate) fn parts_of(structure: &BodyStructure<'_>) -> Vec<RemotePart> {
    let mut parts = Vec::new();
    collect(structure, "", &mut parts);
    parts
}

fn collect(structure: &BodyStructure<'_>, path: &str, parts: &mut Vec<RemotePart>) {
    match structure {
        BodyStructure::Multipart { bodies, .. } => {
            for (index, body) in bodies.iter().enumerate() {
                let child = if path.is_empty() {
                    (index + 1).to_string()
                } else {
                    format!("{path}.{}", index + 1)
                };
                collect(body, &child, parts);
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
        .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then(|| value.to_string()))
}

fn leaf(
    path: &str,
    common: &BodyContentCommon<'_>,
    other: &BodyContentSinglePart<'_>,
) -> RemotePart {
    let disposition = common.disposition.as_ref();
    RemotePart {
        path: path.to_owned(),
        mime_type: format!("{}/{}", common.ty.ty, common.ty.subtype).to_ascii_lowercase(),
        size: other.octets,
        disposition: disposition.map(|disposition| disposition.ty.to_ascii_lowercase()),
        file_name: disposition
            .and_then(|disposition| param(&disposition.params, "filename"))
            .or_else(|| param(&common.ty.params, "name")),
        encoding: match &other.transfer_encoding {
            ContentEncoding::SevenBit => "7bit".into(),
            ContentEncoding::EightBit => "8bit".into(),
            ContentEncoding::Binary => "binary".into(),
            ContentEncoding::Base64 => "base64".into(),
            ContentEncoding::QuotedPrintable => "quoted-printable".into(),
            ContentEncoding::Other(other) => other.to_ascii_lowercase(),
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
}
