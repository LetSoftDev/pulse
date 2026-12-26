//! Writing encrypted mail: the part that is encrypted, with its whole header
//! inside (RFC 9788), and the message around it (PGP/MIME, RFC 3156).
//! Nothing is encrypted here (`pulse-openpgp` does that).

use mail_builder::headers::content_type::ContentType;
use mail_builder::headers::raw::Raw;
use mail_builder::mime::MimePart;
use pulse_core::model::OutgoingMessage;

use crate::MimeError;
use crate::build::{content, header};

/// What is encrypted of `message`: the text, the files and the whole header.
///
/// The header fields that stand outside too are repeated in `HP-Outer`, as
/// they are there ([`OutgoingMessage::envelope`]): so the reader's program
/// can tell what was changed on the way.
///
/// # Errors
///
/// As [`build_message`](crate::build_message).
pub fn build_content(message: &OutgoingMessage) -> Result<Vec<u8>, MimeError> {
    let mut builder = header(message)?;
    for (name, value) in fields(&header(&message.envelope())?.write_to_vec()?) {
        builder = builder.header("HP-Outer", Raw::new(format!("{name}: {value}")));
    }
    // The older parameter is the one most programs know so far.
    let marked = |content_type: ContentType<'static>| {
        content_type
            .attribute("protected-headers", "v1")
            .attribute("hp", "cipher")
    };
    Ok(builder.body(content(message, marked)).write_to_vec()?)
}

/// The message to send around `encrypted`, with the header of `envelope`.
///
/// # Errors
///
/// As [`build_message`](crate::build_message).
pub fn build_encrypted(
    envelope: &OutgoingMessage,
    encrypted: Vec<u8>,
) -> Result<Vec<u8>, MimeError> {
    let version = MimePart::new("application/pgp-encrypted", b"Version: 1\r\n".as_slice());
    let sealed = ContentType::new("application/octet-stream").attribute("name", "encrypted.asc");
    // It is text already, so it goes as it is.
    let sealed = MimePart::new(sealed, encrypted).header(
        "Content-Disposition",
        ContentType::new("inline").attribute("filename", "encrypted.asc"),
    );
    let parts = [version, sealed].map(|part| part.transfer_encoding("7bit"));
    let around =
        ContentType::new("multipart/encrypted").attribute("protocol", "application/pgp-encrypted");
    let body = MimePart::new(around, parts.to_vec());
    Ok(header(envelope)?.body(body).write_to_vec()?)
}

/// The header fields of `raw` that say something about the message itself,
/// unfolded; not those that say how it is written.
fn fields(raw: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(raw);
    let header = text.split("\r\n\r\n").next().unwrap_or_default();
    let unfolded = header.replace("\r\n ", " ").replace("\r\n\t", " ");
    unfolded
        .lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|(name, _)| *name != "MIME-Version" && !name.starts_with("Content-"))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}
