//! A [`MimeCodec`] over a tiny text format, for tests of the services and
//! the sync engine. It is not MIME: `pulse-mime` is the real codec, tested
//! with `.eml` fixtures. Build test mail with [`FakeMimeCodec::mail`].
//!
//! The format: header lines `Name: value`, a blank line, the body.
//! `From`, `To`, `Cc` (addresses separated by `, `), `Subject`,
//! `Message-ID`, `In-Reply-To`, `References` (ids separated by spaces) and
//! `Date` (milliseconds since the epoch) are read. Each `Attachment:
//! <type> <hex content> <name>` line is one attachment, numbered `2`, `3`,
//! … in order. A message without `From`, or with `Unreadable: yes`, is
//! refused with `Protocol`, like mail `pulse-mime` cannot read.
//! `decode_part` has no decoder: it refuses `base64` and
//! `quoted-printable` with `Protocol` (tests use `7bit`) and passes every
//! other encoding through. `clean_html` escapes the HTML (so a test sees
//! it was cleaned) and, with [`RemoteImages::Blocked`], counts every
//! `<img` without a `cid:` as a removed remote image. Each `Image:
//! <content id> <hex content>` header line is one embedded picture (a
//! PNG); `clean_html` writes `shown:` over the `cid:` of those it is given
//! and counts the others as missing. A file starting with `photo` is a
//! picture of 4 by 3 pixels, one from [`meeting`](super::meeting) an
//! invitation. `List-Unsubscribe: <links separated by
//! spaces>` and `List-Unsubscribe-Post: yes` are the unsubscribe headers.
//! With `Encrypted: yes` the body is what [`FakeOpenPgp::encrypted`] gives:
//! header lines and text, hidden from `parse`. `Autocrypt: <key>` is the
//! sender's key; `Autocrypt-Mutual: <key>` one that asks for encrypted mail.
//!
//! `In-Reply-To` and `Reaction: <emoji>` make a reaction (its body is the
//! emoji too).
//!
//! `build` writes the user's signature as `Signature: <escaped text>`.
//!
//! [`FakeOpenPgp::encrypted`]: super::FakeOpenPgp::encrypted

use std::fmt::Write as _;

use async_trait::async_trait;

use crate::model::{
    AttachmentMeta, CleanHtml, Composition, DecryptedContent, EmbeddedImage, EmbeddedImages,
    Encryption, HeaderFacts, ImageFormat, IncomingMessage, Invitation, MessageContent,
    OutgoingMessage, PartialMessage, PhotoPreview, ProtectedHeader, Reaction, RemoteImages,
    SentKey, UnsubscribeHeaders,
};
use crate::ports::MimeCodec;
use crate::rules::normalize_message_id;
use crate::testing::fake_invitation;
use crate::{CoreError, CoreResult, EmailAddress, Mailbox, Timestamp};

/// The fake codec. Stateless.
#[derive(Clone, Copy, Debug, Default)]
pub struct FakeMimeCodec;

impl FakeMimeCodec {
    /// A test message in the fake format: from `from` to `to`, with
    /// `message_id`, date `date_millis` and body `Body of <message_id>`.
    #[must_use]
    pub fn mail(message_id: &str, from: &str, to: &[&str], date_millis: i64) -> Vec<u8> {
        format!(
            "From: {from}\r\nTo: {}\r\nSubject: Hello\r\nMessage-ID: <{message_id}>\r\n\
             Date: {date_millis}\r\n\r\nBody of {message_id}",
            to.join(", ")
        )
        .into_bytes()
    }

    /// Like [`mail`](Self::mail), with the subject `...` and `encrypted`
    /// ([`FakeOpenPgp::encrypted`](super::FakeOpenPgp::encrypted)) as its body.
    #[must_use]
    pub fn encrypted(message_id: &str, from: &str, to: &[&str], encrypted: &str) -> Vec<u8> {
        format!(
            "From: {from}\r\nTo: {}\r\nSubject: ...\r\nMessage-ID: <{message_id}>\r\n\
             Date: 1000\r\nEncrypted: yes\r\n\r\n{encrypted}",
            to.join(", ")
        )
        .into_bytes()
    }
}

#[async_trait]
impl MimeCodec for FakeMimeCodec {
    async fn parse(&self, raw: Vec<u8>, fallback_date: Timestamp) -> CoreResult<IncomingMessage> {
        parse(&raw, fallback_date)
    }

    async fn parse_partial(&self, partial: PartialMessage) -> CoreResult<IncomingMessage> {
        let mut raw = partial.header.clone();
        if let Some((_, body)) = &partial.text {
            raw.extend_from_slice(body);
        }
        let mut message = parse(&raw, partial.fallback_date)?;
        message.attachments = partial
            .parts
            .iter()
            .filter(|part| !part.mime_type.starts_with("text/"))
            .map(|part| AttachmentMeta {
                part_path: part.path.clone(),
                file_name: part.file_name.clone().unwrap_or_else(|| "file".into()),
                mime_type: part.mime_type.clone(),
                size: u64::from(part.size),
            })
            .collect();
        message.partial = true;
        if message.encryption.is_some() {
            message.encryption = Some(Encryption::NotLoaded);
            message.attachments.clear();
        }
        Ok(message)
    }

    async fn encrypted_content(&self, raw: Vec<u8>) -> CoreResult<Option<Vec<u8>>> {
        let text = String::from_utf8_lossy(&raw);
        let (header, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        Ok(is_encrypted(header).then(|| body.as_bytes().to_vec()))
    }

    async fn parse_content(&self, content: Vec<u8>) -> CoreResult<DecryptedContent> {
        // `parse` refuses mail without a sender.
        let text = String::from_utf8_lossy(&content).into_owned();
        let from = header_values(&text, "From").next();
        let raw = match from {
            Some(_) => content,
            None => [b"From: nobody@pulse.example\r\n", content.as_slice()].concat(),
        };
        let message = parse(&raw, Timestamp::from_millis(0))?;
        let readers = message.to.iter().chain(&message.cc);
        Ok(DecryptedContent {
            header: ProtectedHeader {
                from: from.map(|_| message.from.address.clone()),
                readers: header_values(&text, "To")
                    .next()
                    .map(|_| readers.map(|reader| reader.address.clone()).collect()),
                in_reply_to: message.in_reply_to.clone(),
                thread: message.references.first().cloned(),
                complete: false,
            },
            content: MessageContent::from(message),
        })
    }

    async fn attachment_content(&self, raw: Vec<u8>, part_path: String) -> CoreResult<Vec<u8>> {
        let text = String::from_utf8_lossy(&raw);
        let index: usize = part_path
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(2))
            .ok_or_else(|| CoreError::NotFound("no such part".into()))?;
        let line = header_values(&text, "Attachment")
            .nth(index)
            .ok_or_else(|| CoreError::NotFound("no such part".into()))?;
        let hex = line.split(' ').nth(1).unwrap_or_default();
        from_hex(hex).ok_or_else(|| CoreError::Protocol("bad attachment".into()))
    }

    async fn decode_part(&self, body: Vec<u8>, transfer_encoding: String) -> CoreResult<Vec<u8>> {
        let encoding = transfer_encoding.trim();
        if encoding.eq_ignore_ascii_case("base64")
            || encoding.eq_ignore_ascii_case("quoted-printable")
        {
            return Err(CoreError::Protocol(
                "the fake codec decodes no transfer encoding".into(),
            ));
        }
        Ok(body)
    }

    async fn photo_preview(&self, content: Vec<u8>) -> CoreResult<Option<PhotoPreview>> {
        Ok(content.starts_with(b"photo").then(|| PhotoPreview {
            format: ImageFormat::Jpeg,
            width: 4,
            height: 3,
            bytes: content.into(),
        }))
    }

    async fn read_invitation(&self, content: Vec<u8>) -> CoreResult<Option<Invitation>> {
        Ok(fake_invitation::read(&content))
    }

    async fn unsubscribe_headers(&self, raw: Vec<u8>) -> CoreResult<Option<UnsubscribeHeaders>> {
        let text = String::from_utf8_lossy(&raw);
        let links = header_values(&text, "List-Unsubscribe").next();
        Ok(links.map(|links| UnsubscribeHeaders {
            links: links.split_whitespace().map(str::to_owned).collect(),
            one_click: header_values(&text, "List-Unsubscribe-Post").any(|value| value == "yes"),
        }))
    }

    async fn build(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>> {
        // Like `pulse-mime`: Bcc alone is enough, and is never written.
        if message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty() {
            return Err(CoreError::Validation("a message needs a recipient".into()));
        }
        let join = |list: &[Mailbox]| {
            list.iter()
                .map(|m| m.address.as_str().to_owned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut out = format!(
            "From: {}\r\nTo: {}\r\nMessage-ID: <{}>\r\nDate: {}\r\n",
            message.from.address.as_str(),
            join(&message.to),
            message.message_id,
            message.date.as_millis()
        );
        if !message.cc.is_empty() {
            let _ = write!(out, "Cc: {}\r\n", join(&message.cc));
        }
        if let Some(subject) = &message.subject {
            let _ = write!(out, "Subject: {subject}\r\n");
        }
        if let Composition::Reply {
            in_reply_to: Some(id),
            ..
        } = &message.composition
        {
            let _ = write!(out, "In-Reply-To: <{id}>\r\n");
        }
        if let Some(reaction) = &message.reaction {
            let _ = write!(out, "Reaction: {}\r\n", reaction.reaction.text());
        }
        if let Some(signature) = &message.signature {
            let _ = write!(out, "Signature: {}\r\n", signature.escape_default());
        }
        if let Some(key) = &message.key {
            let _ = write!(out, "Autocrypt: {}\r\n", String::from_utf8_lossy(key));
        }
        for attachment in &message.attachments {
            let hex: String = attachment
                .content
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let _ = write!(
                out,
                "Attachment: {} {hex} {}\r\n",
                attachment.mime_type, attachment.file_name
            );
        }
        out.push_str("\r\n");
        out.push_str(&message.body_text);
        Ok(out.into_bytes())
    }

    async fn build_content(&self, message: OutgoingMessage) -> CoreResult<Vec<u8>> {
        self.build(message).await
    }

    async fn build_encrypted(
        &self,
        envelope: OutgoingMessage,
        encrypted: Vec<u8>,
    ) -> CoreResult<Vec<u8>> {
        let envelope = self.build(envelope).await?;
        Ok([b"Encrypted: yes\r\n", envelope.as_slice(), &encrypted].concat())
    }

    async fn clean_html(
        &self,
        html: String,
        remote: RemoteImages,
        embedded: EmbeddedImages,
    ) -> CoreResult<CleanHtml> {
        let count = |found: usize| u32::try_from(found).unwrap_or(u32::MAX);
        let own = html.matches("cid:").count();
        let removed = match remote {
            RemoteImages::Blocked => html.matches("<img").count().saturating_sub(own),
            RemoteImages::Allowed => 0,
        };
        let html = embedded.iter().fold(html, |html, image| {
            let id = &image.content_id;
            html.replace(&format!("cid:{id}"), &format!("shown:{id}"))
        });
        let missing = count(html.matches("cid:").count());
        Ok(CleanHtml::new(escape_html(&html), count(removed)).with_embedded_missing(missing))
    }

    async fn embedded_images(&self, raw: Vec<u8>) -> CoreResult<EmbeddedImages> {
        let text = String::from_utf8_lossy(&raw);
        let images = header_values(&text, "Image").map(|line| {
            let (content_id, hex) = line.split_once(' ')?;
            Some(EmbeddedImage {
                content_id: content_id.to_owned(),
                format: ImageFormat::Png,
                bytes: from_hex(hex)?,
            })
        });
        images
            .collect::<Option<Vec<_>>>()
            .map(EmbeddedImages::new)
            .ok_or_else(|| CoreError::Protocol("bad embedded picture".into()))
    }
}

/// `text` with the five HTML special characters escaped.
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

fn is_encrypted(header: &str) -> bool {
    header_values(header, "Encrypted").any(|value| value == "yes")
}

fn parse(raw: &[u8], fallback_date: Timestamp) -> CoreResult<IncomingMessage> {
    let text = String::from_utf8_lossy(raw);
    let (header, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let one = |name: &str| header_values(header, name).next();
    if one("Unreadable") == Some("yes") {
        return Err(CoreError::Protocol("unreadable test message".into()));
    }
    let from = one("From")
        .and_then(|value| EmailAddress::parse(value).ok())
        .ok_or_else(|| CoreError::Protocol("the message has no sender".into()))?;
    let list = |name: &str| -> Vec<Mailbox> {
        one(name)
            .map(|value| {
                value
                    .split(", ")
                    .filter_map(|a| EmailAddress::parse(a).ok())
                    .map(|a| Mailbox::new(a, None))
                    .collect()
            })
            .unwrap_or_default()
    };
    let encryption = is_encrypted(header).then_some(Encryption::NoKey);
    let attachments = header_values(header, "Attachment")
        .enumerate()
        .map(|(index, line)| {
            let mut fields = line.splitn(3, ' ');
            let mime_type = fields.next().unwrap_or_default().to_owned();
            let size = fields.next().unwrap_or_default().len() as u64 / 2;
            AttachmentMeta {
                part_path: (index + 2).to_string(),
                file_name: fields.next().unwrap_or("file").to_owned(),
                mime_type,
                size,
            }
        })
        .collect();
    let sent_key = |name: &str, asks| {
        let key = one(name)?.as_bytes().to_vec();
        Some(SentKey { key, asks })
    };
    Ok(IncomingMessage {
        message_id: one("Message-ID").and_then(normalize_message_id),
        in_reply_to: one("In-Reply-To").and_then(normalize_message_id),
        references: one("References")
            .map(|value| value.split(' ').filter_map(normalize_message_id).collect())
            .unwrap_or_default(),
        from: Mailbox::new(from, None),
        to: list("To"),
        cc: list("Cc"),
        bcc: list("Bcc"),
        date: one("Date")
            .and_then(|value| value.parse().ok())
            .map_or(fallback_date, Timestamp::from_millis),
        subject: one("Subject").map(str::to_owned),
        body_text: match encryption {
            Some(_) => String::new(),
            None => body.to_owned(),
        },
        quoted_text: None,
        reaction: one("Reaction").and_then(Reaction::parse),
        body_html: None,
        html_omitted: false,
        partial: false,
        encryption,
        content_digest: None,
        quotable: false,
        headers: HeaderFacts {
            autocrypt: sent_key("Autocrypt", false).or_else(|| sent_key("Autocrypt-Mutual", true)),
            ..HeaderFacts::default()
        },
        seen: false,
        starred: false,
        attachments,
        location: None,
    })
}

/// The values of every `name:` line of `header`, in order.
fn header_values<'a>(header: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    let name = name.to_owned();
    header.split("\r\n").filter_map(move |line| {
        let (field, value) = line.split_once(':')?;
        field.eq_ignore_ascii_case(&name).then(|| value.trim())
    })
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
#[path = "fake_mime_tests.rs"]
mod tests;
