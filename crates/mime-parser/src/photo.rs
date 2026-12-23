//! Small copies of photos for the chat (ADR 0017). The sender's file is
//! decoded here, in Rust and within limits, and only its pixels go on: the
//! window's web view never reads the file itself.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, ImageResult, Limits};
use pulse_core::model::{ImageFormat, PhotoPreview};

use crate::embedded::image_format;

/// The longer side of a preview, in pixels: a chat's widest photo on a
/// screen with two pixels per point.
pub const PREVIEW_EDGE: u32 = 800;

/// The most memory a decoded photo may take (256 MiB: about 85 million
/// pixels). A small file can claim far more.
pub const MAX_PHOTO_PIXEL_BYTES: u64 = 256 * 1024 * 1024;

/// A progressive JPEG takes three times the memory of its pixels: until the
/// last scan the decoder keeps two bytes per value besides them, which it
/// does not count against its limit.
const PROGRESSIVE_FACTOR: u64 = 3;

/// Good enough to look at; the file itself is one click away.
const JPEG_QUALITY: u8 = 82;

/// A copy of the picture `content`, at most [`PREVIEW_EDGE`] on its longer
/// side and turned upright. It is a JPEG, or a PNG where the picture is
/// see-through. Colour profiles are dropped with everything else that is
/// not pixels. `None` if `content` is no picture Pulse can draw.
#[must_use]
pub fn photo_preview(content: &[u8]) -> Option<PhotoPreview> {
    let format = match image_format(content)? {
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Gif => image::ImageFormat::Gif,
        ImageFormat::Webp => image::ImageFormat::WebP,
    };
    let picture = decode(content, format).ok()??;
    let picture = if picture.width().max(picture.height()) > PREVIEW_EDGE {
        picture.thumbnail(PREVIEW_EDGE, PREVIEW_EDGE)
    } else {
        picture
    };
    encode(picture).ok()
}

/// The picture turned upright, or `None` if it is too large.
fn decode(content: &[u8], format: image::ImageFormat) -> ImageResult<Option<DynamicImage>> {
    let mut reader = ImageReader::with_format(Cursor::new(content), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PHOTO_PIXEL_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let work = if format == image::ImageFormat::Jpeg && is_progressive(content) {
        PROGRESSIVE_FACTOR
    } else {
        1
    };
    if decoder.total_bytes().saturating_mul(work) > MAX_PHOTO_PIXEL_BYTES {
        return Ok(None);
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(Some(picture))
}

/// Whether the JPEG `content` has the marker of a progressive one. Picture
/// data cannot contain it; metadata can, which only makes the limit stricter.
fn is_progressive(content: &[u8]) -> bool {
    content.windows(2).any(|pair| pair == [0xFF, 0xC2])
}

fn encode(picture: DynamicImage) -> ImageResult<PhotoPreview> {
    let mut bytes = Vec::new();
    let (width, height) = (picture.width(), picture.height());
    let see_through = picture.color().has_alpha()
        && picture
            .to_rgba8()
            .pixels()
            .any(|pixel| pixel.0[3] < u8::MAX);
    let format = if see_through {
        picture
            .to_rgba8()
            .write_with_encoder(PngEncoder::new(&mut bytes))?;
        ImageFormat::Png
    } else {
        picture
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY))?;
        ImageFormat::Jpeg
    };
    Ok(PhotoPreview {
        format,
        width,
        height,
        bytes: bytes.into(),
    })
}

#[cfg(test)]
#[path = "photo_tests.rs"]
mod tests;
