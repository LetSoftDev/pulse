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
        let Some(format) = ImageFormat::of(&bytes) else {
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
