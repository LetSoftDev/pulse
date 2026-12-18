//! Just enough MIME for the fake's `BODYSTRUCTURE` and `BODY[n]`: a
//! single-part message, or a multipart one a single level deep (the
//! contract's test messages). Nested multiparts are reported as one part.
//! Real parsing lives in `pulse-mime`; the core has no MIME parser.

use crate::model::RemotePart;

/// One leaf part: what `BODYSTRUCTURE` reports, and its body bytes.
pub(super) struct Part {
    pub(super) meta: RemotePart,
    pub(super) body: Vec<u8>,
}

/// The leaf parts of `raw`, numbered as IMAP does (`1`, `2`, …).
pub(super) fn parts(raw: &[u8]) -> Vec<Part> {
    let (header, body) = split(raw);
    let content_type = field(header, "content-type").unwrap_or_default();
    let boundary = param(&content_type, "boundary");
    match boundary {
        Some(boundary) if content_type.to_ascii_lowercase().starts_with("multipart/") => {
            let delimiter = format!("\r\n--{boundary}");
            // A leading CRLF lets the first delimiter match like the others.
            let body = [b"\r\n".as_slice(), body].concat();
            let pieces = split_on(&body, delimiter.as_bytes());
            pieces
                .iter()
                .skip(1) // the preamble
                .take_while(|piece| !piece.starts_with(b"--")) // the closing delimiter
                .enumerate()
                .map(|(index, piece)| {
                    // Skip the rest of the delimiter line.
                    let start = piece
                        .windows(2)
                        .position(|w| w == b"\r\n")
                        .map_or(piece.len(), |at| at + 2);
                    let (header, body) = split(&piece[start..]);
                    leaf(&(index + 1).to_string(), header, body)
                })
                .collect()
        }
        _ => vec![leaf("1", header, body)],
    }
}

fn leaf(path: &str, header: &[u8], body: &[u8]) -> Part {
    let content_type = field(header, "content-type").unwrap_or_else(|| "text/plain".into());
    let disposition = field(header, "content-disposition");
    let mime_type = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let meta = RemotePart {
        path: path.to_owned(),
        mime_type,
        size: u32::try_from(body.len()).unwrap_or(u32::MAX),
        disposition: disposition.as_ref().map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        }),
        file_name: disposition
            .as_deref()
            .and_then(|value| param(value, "filename"))
            .or_else(|| param(&content_type, "name")),
        encoding: field(header, "content-transfer-encoding")
            .map_or_else(|| "7bit".into(), |value| value.trim().to_ascii_lowercase()),
        charset: param(&content_type, "charset"),
    };
    Part {
        meta,
        body: body.to_vec(),
    }
}

/// The header (without the blank line) and the body.
fn split(raw: &[u8]) -> (&[u8], &[u8]) {
    match raw.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(at) => (&raw[..at], &raw[at + 4..]),
        None => (raw, &[]),
    }
}

/// An unfolded header field's value, by case-insensitive name.
fn field(header: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(header)
        .replace("\r\n ", " ")
        .replace("\r\n\t", " ");
    text.split("\r\n").find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

/// A `; key=value` parameter, quotes removed.
fn param(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().trim_matches('"').to_owned())
    })
}

fn split_on<'a>(bytes: &'a [u8], delimiter: &[u8]) -> Vec<&'a [u8]> {
    let mut pieces = Vec::new();
    let mut rest = bytes;
    while let Some(at) = rest.windows(delimiter.len()).position(|w| w == delimiter) {
        pieces.push(&rest[..at]);
        rest = &rest[at + delimiter.len()..];
    }
    pieces.push(rest);
    pieces
}
