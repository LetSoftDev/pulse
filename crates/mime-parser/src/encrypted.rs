//! Mail encrypted with OpenPGP (PGP/MIME, RFC 3156), seen from outside: the
//! encrypted bytes. Nothing is decrypted here (`pulse-openpgp` does that).

use mail_parser::{Message, PartKind};

use crate::MimeError;
use crate::parser::parse;

/// Whether `message` says it is encrypted with OpenPGP: `multipart/encrypted`
/// around everything else. An encrypted part inside of a message is a file
/// like any other: what stands around it is not protected, and showing both
/// as one would hide that.
pub(crate) fn is_encrypted(message: &Message<'_>) -> bool {
    message.content_type().is_some_and(|content| {
        let is =
            |value: Option<&str>, wanted| value.is_some_and(|v| v.eq_ignore_ascii_case(wanted));
        is(Some(content.ctype()), "multipart")
            && is(content.subtype(), "encrypted")
            && is(content.attribute("protocol"), "application/pgp-encrypted")
    })
}

/// The encrypted bytes of `raw`: its second part, after the one that only
/// says `Version: 1`. `None` if `raw` is not encrypted.
///
/// # Errors
///
/// [`MimeError::NoEncryptedPart`] if it says it is and has no such part; as
/// [`parse_message`](crate::parse_message) otherwise.
pub fn encrypted_content(raw: &[u8]) -> Result<Option<Vec<u8>>, MimeError> {
    let message = parse(raw)?;
    if !is_encrypted(&message) {
        return Ok(None);
    }
    message
        .root()
        .root_part()
        .children()
        .nth(1)
        .filter(|part| !matches!(part.kind(), PartKind::Multipart))
        .map(|part| Some(part.decoded().into_owned()))
        .ok_or(MimeError::NoEncryptedPart)
}
