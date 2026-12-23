//! The pictures a message carries for its own HTML (`cid:`), for "Show
//! original" (ADR 0014).

use mail_parser::{Message, PartFlags, PartKind};
use pulse_core::model::{EmbeddedImage, EmbeddedImages, ImageFormat};

use crate::MimeError;
use crate::cid::references;
use crate::parts::html_bodies;

/// The most decoded picture bytes one shown original holds. They become
/// base64 text in the frame's document, so this bounds that document too.
/// A few phone photos fit; what does not is left out and counted.
pub const MAX_EMBEDDED_BYTES: usize = 10 * 1024 * 1024;

/// The most pictures one shown original holds. The largest newsletters
/// carry some tens.
pub const MAX_EMBEDDED_IMAGES: usize = 200;

/// The pictures of the raw message `raw` that its HTML refers to, in the
/// message's order, within [`MAX_EMBEDDED_BYTES`] and
/// [`MAX_EMBEDDED_IMAGES`]. A picture that does not fit is skipped, and
/// smaller ones after it still go in.
pub fn embedded_images(raw: &[u8]) -> Result<EmbeddedImages, MimeError> {
    let message = crate::parser::parse(raw)?;
    Ok(EmbeddedImages::new(shown_images(&message)))
}

fn shown_images(message: &Message<'_>) -> Vec<EmbeddedImage> {
    let referenced = references(&html_bodies(message));
    let mut images: Vec<EmbeddedImage> = Vec::new();
    let mut left = MAX_EMBEDDED_BYTES;
    for part in message.root().parts() {
        if images.len() == MAX_EMBEDDED_IMAGES {
            break;
        }
        let Some(content_id) = part.content_id().filter(|id| referenced.contains(*id)) else {
            continue;
        };
        if matches!(part.kind(), PartKind::Multipart)
            || part.flags().contains(PartFlags::LIMIT_REACHED)
            || part.decoded_len() > left
        {
            continue;
        }
        let bytes = part.decoded();
        let Some(format) = image_format(&bytes) else {
            continue;
        };
        left = left.saturating_sub(bytes.len());
        images.push(EmbeddedImage {
            content_id: content_id.to_owned(),
            format,
            bytes: bytes.into_owned(),
        });
    }
    images
}

/// What a picture's first bytes say it is. The part's declared type is not
/// asked: mail programs often send `application/octet-stream`, and a wrong
/// claim must not decide how the frame reads the bytes.
pub(crate) fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_read_from_the_bytes() {
        for (bytes, format) in [
            (&b"\x89PNG\r\n\x1a\nrest"[..], Some(ImageFormat::Png)),
            (b"\xff\xd8\xff\xe0", Some(ImageFormat::Jpeg)),
            (b"GIF89a", Some(ImageFormat::Gif)),
            (b"RIFF\x00\x00\x00\x00WEBPVP8 ", Some(ImageFormat::Webp)),
            (b"RIFF\x00\x00\x00\x00WAVE", None),
            (b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", None),
            (b"", None),
        ] {
            assert_eq!(image_format(bytes), format, "{bytes:?}");
        }
    }
}
