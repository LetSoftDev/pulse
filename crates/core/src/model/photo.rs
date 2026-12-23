//! Photos in the chat (ADR 0017): which attachments show as pictures, and
//! the small copy Pulse draws of them.

use std::fmt;
use std::sync::Arc;

use super::{AttachmentMeta, DraftAttachment, ImageFormat};

/// The largest file shown as a photo (15 MiB). Photos are downloaded
/// without asking; anything larger waits for the user, as a file.
pub const MAX_PHOTO_BYTES: u64 = 15 * 1024 * 1024;

/// Extensions of photos sent with the generic type
/// `application/octet-stream`.
const PHOTO_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "gif", "webp"];

/// A small copy of a photo, drawn anew from its pixels: nothing else of
/// the sender's file is in it.
///
/// `Debug` shows the format and the sizes only: the content is mail.
#[derive(Clone, PartialEq, Eq)]
pub struct PhotoPreview {
    /// The format of `bytes`.
    pub format: ImageFormat,
    /// Its width in pixels, after the photo was turned upright.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// The picture file.
    pub bytes: Arc<[u8]>,
}

impl fmt::Debug for PhotoPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhotoPreview")
            .field("format", &self.format)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl AttachmentMeta {
    /// Whether the chat shows it as a picture: a type Pulse can draw, and
    /// at most [`MAX_PHOTO_BYTES`]. The bytes may still turn out to be
    /// something else.
    #[must_use]
    pub fn is_photo(&self) -> bool {
        is_photo(&self.mime_type, &self.file_name, self.size)
    }
}

impl DraftAttachment {
    /// As [`AttachmentMeta::is_photo`].
    #[must_use]
    pub fn is_photo(&self) -> bool {
        is_photo(&self.mime_type, &self.file_name, self.size)
    }
}

fn is_photo(mime_type: &str, file_name: &str, size: u64) -> bool {
    let drawable = match mime_type.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" | "image/pjpeg" | "image/png" | "image/gif" | "image/webp" => {
            true
        }
        "application/octet-stream" => file_name.rsplit_once('.').is_some_and(|(_, extension)| {
            PHOTO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        }),
        _ => false,
    };
    drawable && size <= MAX_PHOTO_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_known_by_type_then_by_name_and_have_a_size_limit() {
        for (mime, name, size, expected) in [
            ("image/jpeg", "a.jpg", 1, true),
            ("IMAGE/PNG", "a", 1, true),
            ("application/octet-stream", "IMG_1.JPG", 1, true),
            ("application/octet-stream", "plan.pdf", 1, false),
            ("application/octet-stream", "jpg", 1, false),
            ("image/svg+xml", "a.svg", 1, false),
            ("image/heic", "a.heic", 1, false),
            ("application/pdf", "a.jpg", 1, false),
            ("image/jpeg", "a.jpg", MAX_PHOTO_BYTES, true),
            ("image/jpeg", "a.jpg", MAX_PHOTO_BYTES + 1, false),
        ] {
            assert_eq!(is_photo(mime, name, size), expected, "{mime} {name} {size}");
        }
    }

    #[test]
    fn debug_shows_format_and_sizes_only() {
        let preview = PhotoPreview {
            format: ImageFormat::Jpeg,
            width: 4,
            height: 3,
            bytes: b"secret".as_slice().into(),
        };
        assert_eq!(
            format!("{preview:?}"),
            "PhotoPreview { format: Jpeg, width: 4, height: 3, bytes: 6 }"
        );
    }
}
