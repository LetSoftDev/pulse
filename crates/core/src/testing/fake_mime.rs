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
//! picture of 4 by 3 pixels.

use std::fmt::Write as _;

use async_trait::async_trait;

use crate::model::{
    AttachmentMeta, CleanHtml, EmbeddedImage, EmbeddedImages, HeaderFacts, ImageFormat,
    IncomingMessage, OutgoingMessage, PartialMessage, PhotoPreview, RemoteImages,
};
use crate::ports::MimeCodec;
use crate::rules::normalize_message_id;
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
        Ok(message)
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
    Ok(IncomingMessage {
        message_id: one("Message-ID").and_then(normalize_message_id),
        in_reply_to: one("In-Reply-To").and_then(normalize_message_id),
        references: one("References")
            .map(|value| value.split(' ').map(str::to_owned).collect())
            .unwrap_or_default(),
        from: Mailbox::new(from, None),
        to: list("To"),
        cc: list("Cc"),
        bcc: list("Bcc"),
        date: one("Date")
            .and_then(|value| value.parse().ok())
            .map_or(fallback_date, Timestamp::from_millis),
        subject: one("Subject").map(str::to_owned),
        body_text: body.to_owned(),
        quoted_text: None,
        body_html: None,
        html_omitted: false,
        partial: false,
        headers: HeaderFacts::default(),
        seen: false,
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
mod tests {
    use super::*;
    use crate::model::{Composition, OutgoingAttachment};

    #[tokio::test]
    async fn decode_part_passes_plain_bodies_and_refuses_encoded_ones() {
        for encoding in ["7bit", "8bit", "binary", "x-unknown"] {
            let body = FakeMimeCodec
                .decode_part(b"%PDF".to_vec(), encoding.into())
                .await
                .unwrap();
            assert_eq!(body, b"%PDF");
        }
        for encoding in ["base64", "Quoted-Printable"] {
            let refused = FakeMimeCodec
                .decode_part(b"JVBERg==".to_vec(), encoding.into())
                .await;
            assert!(
                matches!(refused, Err(CoreError::Protocol(_))),
                "{refused:?}"
            );
        }
    }
    use crate::testing::fixtures::{OWNER, mailbox};

    #[tokio::test]
    async fn build_and_parse_round_trip() {
        let message = OutgoingMessage {
            message_id: "out-1@pulse.example".into(),
            from: mailbox(OWNER, None),
            to: vec![mailbox("anna@pulse.example", None)],
            cc: Vec::new(),
            bcc: Vec::new(),
            date: Timestamp::from_millis(7),
            subject: Some("Hi".into()),
            body_text: "Hello Anna".into(),
            composition: Composition::New,
            attachments: vec![OutgoingAttachment {
                file_name: "plan.txt".into(),
                mime_type: "text/plain".into(),
                content: b"abc".to_vec(),
            }],
        };
        let raw = FakeMimeCodec.build(message).await.unwrap();
        let parsed = FakeMimeCodec
            .parse(raw.clone(), Timestamp::from_millis(0))
            .await
            .unwrap();
        assert_eq!(parsed.message_id.as_deref(), Some("out-1@pulse.example"));
        assert_eq!(parsed.body_text, "Hello Anna");
        assert_eq!(parsed.date, Timestamp::from_millis(7));
        assert_eq!(parsed.attachments[0].part_path, "2");
        let content = FakeMimeCodec
            .attachment_content(raw, "2".into())
            .await
            .unwrap();
        assert_eq!(content, b"abc");
    }

    #[tokio::test]
    async fn clean_html_escapes_the_html() {
        for images in [RemoteImages::Blocked, RemoteImages::Allowed] {
            let clean = FakeMimeCodec
                .clean_html(
                    "<b class='x'>Tom & \"Anna\"</b>".into(),
                    images,
                    EmbeddedImages::default(),
                )
                .await
                .unwrap();
            assert_eq!(
                clean.html(),
                "&lt;b class=&#39;x&#39;&gt;Tom &amp; &quot;Anna&quot;&lt;/b&gt;"
            );
            assert_eq!(clean.remote_images_removed(), 0);
        }
    }

    #[tokio::test]
    async fn clean_html_counts_images_only_when_blocked() {
        let html = "<img src='https://a.example/1.png'><img src='x'>";
        let blocked = FakeMimeCodec
            .clean_html(
                html.into(),
                RemoteImages::Blocked,
                EmbeddedImages::default(),
            )
            .await
            .unwrap();
        let allowed = FakeMimeCodec
            .clean_html(
                html.into(),
                RemoteImages::Allowed,
                EmbeddedImages::default(),
            )
            .await
            .unwrap();
        assert_eq!(blocked.remote_images_removed(), 2);
        assert_eq!(allowed.remote_images_removed(), 0);
        assert_eq!(blocked.html(), allowed.html());
    }

    #[tokio::test]
    async fn unreadable_and_senderless_mail_is_refused() {
        let mut raw = FakeMimeCodec::mail("x@pulse.example", "anna@pulse.example", &[OWNER], 1);
        raw.splice(0..0, b"Unreadable: yes\r\n".iter().copied());
        for raw in [raw, b"Subject: x\r\n\r\n".to_vec()] {
            assert!(matches!(
                FakeMimeCodec.parse(raw, Timestamp::from_millis(0)).await,
                Err(CoreError::Protocol(_))
            ));
        }
    }
}
