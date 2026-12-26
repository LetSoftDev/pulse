//! Reading the header inside of an encrypted message (RFC 9788).

use mail_parser::Message;
use pulse_core::model::ProtectedHeader;

use crate::headers::{mailboxes, message_ids};
use crate::parser::parse;

/// What the decrypted `inside` says about the header around it.
///
/// A program that hides something writes in `HP-Outer` what it put outside
/// instead, so that is what has to be there. If no sender is among it, which
/// every message has, the list is not whole and proves nothing.
pub(crate) fn protected_header(inside: &Message<'_>) -> ProtectedHeader {
    let from = mailboxes(inside.from()).into_iter().next();
    let from = from.map(|from| from.address);
    let outside = outer_fields(inside);
    let header = match parse(&outside) {
        Ok(outside) if outside.headers().contains("From") => read(&outside, true),
        _ => {
            let content_type = inside.content_type();
            let complete = content_type.is_some_and(|kind| kind.attribute("hp").is_some());
            read(inside, complete)
        }
    };
    ProtectedHeader { from, ..header }
}

/// The fields `HP-Outer` lists, as a header of their own.
fn outer_fields(inside: &Message<'_>) -> Vec<u8> {
    let mut fields = Vec::new();
    for field in inside.headers().all("HP-Outer") {
        fields.extend_from_slice(field.raw_value().trim_ascii());
        fields.extend_from_slice(b"\r\n");
    }
    fields.extend_from_slice(b"\r\n");
    fields
}

fn read(header: &Message<'_>, complete: bool) -> ProtectedHeader {
    let fields = header.headers();
    let named = fields.contains("To") || fields.contains("Cc");
    let readers = [header.to(), header.cc()].into_iter().flat_map(mailboxes);
    ProtectedHeader {
        from: None,
        readers: named.then(|| readers.map(|reader| reader.address).collect()),
        in_reply_to: message_ids(header.in_reply_to()).into_iter().next(),
        thread: message_ids(header.references()).into_iter().next(),
        complete,
    }
}
