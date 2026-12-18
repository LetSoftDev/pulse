//! Decoding one part fetched on its own (`MimeCodec::decode_part`).

use mail_parser::Encoding;

/// Decodes `body` from its Content-Transfer-Encoding `encoding` (any case,
/// surrounding spaces ignored). Malformed base64 or quoted-printable is
/// decoded as far as it goes; an encoding other than the five of RFC 2045
/// cannot be decoded, so the bytes come back as they are.
#[must_use]
pub fn decode_transfer(body: &[u8], encoding: &str) -> Vec<u8> {
    // mail-parser's own name parser is private; these are RFC 2045's.
    let encoding = encoding.trim();
    let decoder = if encoding.eq_ignore_ascii_case("base64") {
        Encoding::Base64
    } else if encoding.eq_ignore_ascii_case("quoted-printable") {
        Encoding::QuotedPrintable
    } else {
        Encoding::None
    };
    decoder.decode(body).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_with_line_breaks_is_decoded() {
        assert_eq!(
            decode_transfer(b"JVBE\r\nRi0x\r\n", "base64"),
            b"%PDF-1".to_vec()
        );
        assert_eq!(decode_transfer(b"JVBERi0x", " BASE64 "), b"%PDF-1".to_vec());
    }

    #[test]
    fn quoted_printable_is_decoded() {
        assert_eq!(
            decode_transfer(b"caf=C3=A9 =\r\nau lait", "Quoted-Printable"),
            "café au lait".as_bytes().to_vec()
        );
    }

    #[test]
    fn identity_encodings_keep_the_bytes() {
        for encoding in ["7bit", "8BIT", "binary"] {
            assert_eq!(decode_transfer(b"a=41\r\n", encoding), b"a=41\r\n".to_vec());
        }
    }

    #[test]
    fn an_unknown_encoding_keeps_the_bytes() {
        assert_eq!(
            decode_transfer(b"begin 644 x", "x-uuencode"),
            b"begin 644 x".to_vec()
        );
    }
}
