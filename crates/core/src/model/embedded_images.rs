//! Pictures a message carries inside itself and its HTML shows through
//! `cid:` (RFC 2392), for "Show original" (ADR 0014).

use std::fmt;
use std::sync::Arc;

/// The picture formats an original shows. Every other one (SVG above all,
/// which is markup) is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
}

impl ImageFormat {
    /// The format's MIME type.
    #[must_use]
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

/// One picture inside a message.
///
/// `Debug` shows the format and the size only: the content is mail, and a
/// Content-ID often holds the sender's host name.
#[derive(Clone, PartialEq, Eq)]
pub struct EmbeddedImage {
    /// The part's Content-ID, without the angle brackets.
    pub content_id: String,
    /// What the bytes are, read from the bytes themselves.
    pub format: ImageFormat,
    /// The decoded content.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for EmbeddedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmbeddedImage")
            .field("format", &self.format)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// The pictures inside one message that its HTML refers to. Cheap to
/// clone. Empty until they are fetched
/// ([`Pulse::embedded_images`](crate::facade::Pulse::embedded_images)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmbeddedImages(Arc<Vec<EmbeddedImage>>);

impl EmbeddedImages {
    /// These pictures.
    #[must_use]
    pub fn new(images: Vec<EmbeddedImage>) -> Self {
        Self(Arc::new(images))
    }

    /// The picture with this Content-ID (without the angle brackets).
    #[must_use]
    pub fn find(&self, content_id: &str) -> Option<&EmbeddedImage> {
        self.0.iter().find(|image| image.content_id == content_id)
    }

    /// Every picture, in the message's order.
    pub fn iter(&self) -> impl Iterator<Item = &EmbeddedImage> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn images() -> EmbeddedImages {
        EmbeddedImages::new(vec![EmbeddedImage {
            content_id: "logo@pulse.example".into(),
            format: ImageFormat::Png,
            bytes: b"Budget".to_vec(),
        }])
    }

    #[test]
    fn debug_shows_formats_and_sizes_only() {
        assert_eq!(
            format!("{:?}", images()),
            "EmbeddedImages([EmbeddedImage { format: Png, bytes: 6, .. }])"
        );
    }

    #[test]
    fn a_picture_is_found_by_its_whole_content_id() {
        assert!(images().find("logo@pulse.example").is_some());
        assert!(images().find("logo").is_none());
    }
}
