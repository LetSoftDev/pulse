//! Outgoing mail → MIME bytes (RFC 5322, 2045–2049, 2047, 2231). The text
//! the user typed comes first; a reply quotes the original below it, a
//! forward carries it below a header block.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address;
use mail_builder::headers::content_type::ContentType;
use mail_builder::headers::date::Date;
use mail_builder::headers::raw::Raw;
use mail_builder::mime::MimePart;
use pulse_core::Mailbox;
use pulse_core::model::{Composition, OriginalMessage, OutgoingMessage};

use crate::MimeError;
use crate::autocrypt::autocrypt_value;
use crate::file_name::safe_file_name;
use crate::reaction::reaction_part;

/// The MIME bytes of `message`. Every header value goes through
/// `mail-builder`, which encodes what is not plain ASCII, so a subject or
/// name cannot add headers.
///
/// `message.bcc` is never written: the bytes are what every recipient
/// gets, Bcc ones included, and what is appended to Sent (ADR 0004). The
/// Bcc list reaches the server only as SMTP `RCPT TO`. A message with
/// only Bcc recipients gets `To: undisclosed-recipients:;`, as RFC 5322
/// §3.6.3 suggests, so no recipient sees an empty or missing `To`.
pub fn build_message(message: &OutgoingMessage) -> Result<Vec<u8>, MimeError> {
    let content = content(message, |content_type| content_type);
    Ok(header(message)?.body(content).write_to_vec()?)
}

/// The header of `message`, without a body yet.
pub(crate) fn header(message: &OutgoingMessage) -> Result<MessageBuilder<'_>, MimeError> {
    if message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty() {
        return Err(MimeError::NoRecipients);
    }
    let mut builder = MessageBuilder::new()
        .message_id(message.message_id.as_str())
        .from(address(&message.from))
        .date(Date::new(message.date.as_millis().div_euclid(1_000)));
    if !message.to.is_empty() {
        builder = builder.to(addresses(&message.to));
    } else if message.cc.is_empty() {
        builder = builder.to(Address::new_group(
            Some("undisclosed-recipients"),
            Vec::new(),
        ));
    }
    if !message.cc.is_empty() {
        builder = builder.cc(addresses(&message.cc));
    }
    if let Some(subject) = &message.subject {
        builder = builder.subject(subject.as_str());
    }
    let (in_reply_to, references) = match &message.composition {
        Composition::Reply {
            in_reply_to,
            references,
            ..
        } => (in_reply_to.as_deref(), references.as_slice()),
        Composition::Continuation { references } => (None, references.as_slice()),
        Composition::New | Composition::Forward { .. } => (None, &[][..]),
    };
    if let Some(in_reply_to) = in_reply_to {
        builder = builder.in_reply_to(in_reply_to);
    }
    if !references.is_empty() {
        builder = builder.references(references.to_vec());
    }
    if let Some(key) = &message.key {
        let value = autocrypt_value(&message.from.address, key);
        builder = builder.header("Autocrypt", Raw::new(value));
    }
    Ok(builder)
}

/// The text and the files of `message`. `marked` may add to the type of the
/// outermost part.
pub(crate) fn content<'x>(
    message: &'x OutgoingMessage,
    marked: impl FnOnce(ContentType<'static>) -> ContentType<'static>,
) -> MimePart<'x> {
    if let Some(reaction) = &message.reaction {
        return reaction_part(reaction, &message.from, marked);
    }
    let text = || ContentType::new("text/plain").attribute("charset", "utf-8");
    if message.attachments.is_empty() {
        return MimePart::new(marked(text()), body(message));
    }
    let files = message.attachments.iter().map(|attachment| {
        MimePart::new(
            safe_mime_type(&attachment.mime_type),
            attachment.content.as_slice(),
        )
        .attachment(safe_file_name(Some(&attachment.file_name), "attachment"))
    });
    let parts: Vec<_> = std::iter::once(MimePart::new(text(), body(message)))
        .chain(files)
        .collect();
    MimePart::new(marked(ContentType::new("multipart/mixed")), parts)
}

fn address(mailbox: &Mailbox) -> Address<'_> {
    Address::new_address(mailbox.name.as_deref(), mailbox.address.as_str())
}

fn addresses(mailboxes: &[Mailbox]) -> Address<'_> {
    Address::new_list(mailboxes.iter().map(address).collect())
}

/// The text part: what the user typed, the signature, then the quote or
/// forwarded block.
/// Every line end becomes `\n`, which mail-builder writes as CRLF: a bare
/// CR would reach the stored MIME, and SMTP would send it differently from
/// the copy appended to Sent.
fn body(message: &OutgoingMessage) -> String {
    let typed = signed(message.body_text.trim_end(), message.signature.as_deref());
    let text = match &message.composition {
        Composition::New
        | Composition::Continuation { .. }
        | Composition::Reply { original: None, .. } => typed,
        Composition::Reply {
            original: Some(original),
            ..
        } => format!("{typed}\n\n{}", reply_quote(original)),
        Composition::Forward { original } => format!("{typed}\n\n{}", forward_block(original)),
    };
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `typed` with the signature below `-- `, the line mail programs know it by
/// (RFC 3676 §4.3).
fn signed(typed: &str, signature: Option<&str>) -> String {
    match signature {
        None => typed.to_owned(),
        Some(signature) if typed.is_empty() => format!("-- \n{signature}"),
        Some(signature) => format!("{typed}\n\n-- \n{signature}"),
    }
}

/// "On <date>, Anna <anna@…> wrote:" and the original's lines with `> `.
fn reply_quote(original: &OriginalMessage) -> String {
    let mut quoted: Vec<String> = original
        .body_text
        .trim_end()
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect();
    // An empty original still gets one `>` line, so readers (Pulse's
    // quote splitting included) see a quote, not a dangling attribution.
    if quoted.is_empty() {
        quoted.push(">".to_owned());
    }
    format!(
        "On {}, {} wrote:\n{}",
        rfc822_date(original),
        person(&original.from),
        quoted.join("\n")
    )
}

/// The header block Gmail and Apple Mail use for inline forwards.
fn forward_block(original: &OriginalMessage) -> String {
    let to: Vec<String> = original.to.iter().map(person).collect();
    format!(
        "---------- Forwarded message ---------\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}\n\n{}",
        person(&original.from),
        rfc822_date(original),
        original.subject.as_deref().unwrap_or_default(),
        to.join(", "),
        original.body_text.trim_end()
    )
}

fn person(mailbox: &Mailbox) -> String {
    match &mailbox.name {
        Some(name) => format!("{name} <{}>", mailbox.address.as_str()),
        None => mailbox.address.as_str().to_owned(),
    }
}

/// In UTC: the core has no time zone, and RFC 5322 dates carry their
/// offset, so readers convert it.
fn rfc822_date(original: &OriginalMessage) -> String {
    Date::new(original.date.as_millis().div_euclid(1_000)).to_rfc822()
}

/// `type/subtype` if `mime_type` is one (RFC 2045 token characters only),
/// else `application/octet-stream`: the value goes into a header.
fn safe_mime_type(mime_type: &str) -> String {
    let token = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c))
    };
    match mime_type.trim().split_once('/') {
        Some((kind, subtype)) if token(kind) && token(subtype) => mime_type.trim().to_lowercase(),
        _ => "application/octet-stream".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_types_are_checked_before_use() {
        assert_eq!(safe_mime_type("Application/PDF"), "application/pdf");
        assert_eq!(safe_mime_type("image/svg+xml"), "image/svg+xml");
        for bad in [
            "",
            "pdf",
            "text/plain\r\nBcc: x",
            "text/",
            "a/b/c",
            "text/plain; x=y",
        ] {
            assert_eq!(safe_mime_type(bad), "application/octet-stream", "{bad:?}");
        }
    }
}
