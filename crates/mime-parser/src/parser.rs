//! The one place `mail-parser` is configured, with the limits that bound
//! the work a hostile message can cause.
//!
//! `mail-parser` 1.x parses iteratively into flat vectors: no recursion,
//! no recursive drop, so nesting cannot exhaust the stack (see
//! `tests/limits.rs`). Its limits are reached silently: what lies beyond
//! stays in one unparsed part, flagged, and the rest of the message still
//! reads. The limits below are far above real mail and keep memory and
//! time linear in the size of the message.

use mail_parser::{Message, MessageParser};

use crate::MimeError;

/// Messages larger than this are refused with [`MimeError::TooLarge`]. Most
/// servers refuse mail over 25–50 MB of encoded content, and a parse needs
/// a few times the message size in memory, so this bounds the memory one
/// message can take.
pub const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Containers (multiparts and attached messages) nested inside each other,
/// the message itself included. Real mail nests a handful; a forwarded
/// chain of attached messages maybe a dozen. Deeper ones stay unopened.
pub(crate) const MAX_DEPTH: usize = 32;

/// Parts in one message, attached messages included. A large mailing list
/// digest has a few hundred. The rest of a message past the limit stays in
/// its last part.
pub(crate) const MAX_PARTS: usize = 2_000;

/// Header fields in the whole message. Long `Received` chains and DKIM
/// signatures make a few hundred per message.
pub(crate) const MAX_HEADERS: usize = 10_000;

/// Bytes in one header block. Large recipient lists reach some tens of
/// kilobytes.
pub(crate) const MAX_HEADER_BLOCK_BYTES: usize = 512 * 1024;

/// Values parsed out of header fields in the whole message: addresses,
/// message ids, parameters. Enough for a message to some thousands of
/// recipients.
pub(crate) const MAX_HEADER_VALUES: usize = 50_000;

/// Parses `raw` with Pulse's limits.
///
/// Attached messages sent base64 or quoted-printable encoded are not
/// decoded and parsed (`max_encoded_nesting(0)`): Pulse shows an attached
/// message as one attachment and never reads inside it, and decoding them
/// would copy the message once more for every level.
pub(crate) fn parse(raw: &[u8]) -> Result<Message<'_>, MimeError> {
    if raw.len() > MAX_MESSAGE_BYTES {
        return Err(MimeError::TooLarge);
    }
    MessageParser::new()
        .max_depth(MAX_DEPTH)
        .max_parts(MAX_PARTS)
        .max_encoded_nesting(0)
        .max_headers(MAX_HEADERS)
        .max_header_size(MAX_HEADER_BLOCK_BYTES)
        .max_header_values(MAX_HEADER_VALUES)
        .parse(raw)
        .ok_or(MimeError::NotAMessage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_over_the_size_limit_are_refused() {
        let mut raw = b"From: anna@pulse.example\r\n\r\n".to_vec();
        raw.resize(MAX_MESSAGE_BYTES + 1, b'x');
        assert!(matches!(parse(&raw), Err(MimeError::TooLarge)));
        raw.truncate(MAX_MESSAGE_BYTES);
        assert!(parse(&raw).is_ok());
    }

    #[test]
    fn bytes_without_headers_are_not_a_message() {
        assert!(matches!(parse(b"hello"), Err(MimeError::NotAMessage)));
    }

    /// Encoded attached messages stay one opaque part, so a hostile one
    /// costs no more than any attachment.
    #[test]
    fn encoded_attached_messages_are_not_parsed() {
        let raw = b"From: anna@pulse.example\r\nContent-Type: message/rfc822\r\n\
            Content-Transfer-Encoding: base64\r\n\r\nRnJvbTogYkBwdWxzZS5leGFtcGxlDQoNCmhp\r\n";
        let message = parse(raw).unwrap();
        assert_eq!(message.messages().len(), 1);
    }
}
