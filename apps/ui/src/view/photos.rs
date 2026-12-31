//! Photos on bubbles and in the composer (P13, ADR 0017): what each file
//! shows while its preview is awaited, once it is there, and without one.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use pulse_core::AttachmentId;
use pulse_core::model::{ImageFormat, PhotoPreview};

use crate::view::timeline::TimelineItem;

/// A preview as the page shows it. No `Debug`: it is mail.
#[derive(Clone, PartialEq, Eq)]
pub struct PhotoView {
    /// The picture as a `data:` URL: the page loads nothing.
    pub src: Arc<str>,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// The picture in `bytes` as a `data:` URL.
#[must_use]
pub fn data_url(format: ImageFormat, bytes: &[u8]) -> String {
    let bytes = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{};base64,{bytes}", format.mime_type())
}

impl From<&PhotoPreview> for PhotoView {
    fn from(preview: &PhotoPreview) -> Self {
        Self {
            src: data_url(preview.format, &preview.bytes).into(),
            width: preview.width,
            height: preview.height,
        }
    }
}

/// The picture side of a file.
#[derive(Clone, Default, PartialEq, Eq)]
pub enum PhotoState {
    /// Not a photo, or one that cannot be shown: a plain file.
    #[default]
    None,
    /// A photo whose preview is awaited.
    Awaited,
    /// A photo.
    Ready(PhotoView),
}

impl PhotoState {
    /// The preview, once it is there.
    #[must_use]
    pub fn ready(&self) -> Option<&PhotoView> {
        match self {
            Self::Ready(photo) => Some(photo),
            Self::None | Self::Awaited => None,
        }
    }
}

/// The previews a conversation has asked for; `None` for a photo that
/// cannot be shown. Photos not in it are awaited.
pub type Photos = HashMap<AttachmentId, Option<PhotoView>>;

/// Puts the previews of `photos` on the files of `items`.
pub fn fill(items: &mut [TimelineItem], photos: &Photos) {
    let bubbles = items.iter_mut().filter_map(|item| match item {
        TimelineItem::Message(bubble) => Some(bubble),
        _ => None,
    });
    for file in bubbles.flat_map(|bubble| &mut bubble.files) {
        if let (PhotoState::Awaited, Some(answer)) = (&file.photo, photos.get(&file.id)) {
            file.photo = answer.clone().map_or(PhotoState::None, PhotoState::Ready);
        }
    }
}

/// The width and height a lone photo's tile gets: its own proportions,
/// but never a strip or a column (between 3:4 and 2:1).
#[must_use]
pub fn tile_ratio(photo: Option<&PhotoView>) -> (u32, u32) {
    match photo {
        Some(PhotoView { width, height, .. }) if *width > height * 2 => (2, 1),
        Some(PhotoView { width, height, .. }) if *width * 4 < height * 3 => (3, 4),
        Some(photo) => (photo.width, photo.height),
        None => (4, 3),
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::ImageFormat;

    use super::*;

    fn photo(width: u32, height: u32) -> PhotoView {
        PhotoView::from(&PhotoPreview {
            format: ImageFormat::Jpeg,
            width,
            height,
            bytes: b"photo".as_slice().into(),
        })
    }

    #[test]
    fn a_preview_becomes_a_data_url() {
        assert_eq!(&*photo(4, 3).src, "data:image/jpeg;base64,cGhvdG8=");
    }

    #[test]
    fn a_lone_photo_keeps_its_proportions_within_limits() {
        for (size, expected) in [
            ((800, 600), (800, 600)),
            ((800, 100), (2, 1)),
            ((100, 800), (3, 4)),
        ] {
            assert_eq!(tile_ratio(Some(&photo(size.0, size.1))), expected);
        }
        assert_eq!(tile_ratio(None), (4, 3));
    }
}
