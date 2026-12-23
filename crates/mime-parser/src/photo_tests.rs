//! Tests of [`photo_preview`] on pictures drawn here: no photo of anyone
//! is in the repository.

use image::{ExtendedColorType, ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

use super::*;

const LEFT: Rgb<u8> = Rgb([200, 30, 30]);
const RIGHT: Rgb<u8> = Rgb([30, 30, 200]);

/// A picture whose halves differ, so turning it shows.
fn halves(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(
        width,
        height,
        |x, _| if x < width / 2 { LEFT } else { RIGHT },
    )
}

fn jpeg(picture: &RgbImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    picture
        .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 95))
        .unwrap();
    bytes
}

/// `jpeg` with an EXIF block that says how to turn it (and names its
/// author, as cameras do).
fn with_exif_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    exif.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
    exif.extend(b"secret author");
    let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
    [&jpeg[..2], b"\xff\xe1", &length, &exif, &jpeg[2..]].concat()
}

fn pixels(preview: &PhotoPreview) -> RgbImage {
    let picture = image::load_from_memory(&preview.bytes).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (preview.width, preview.height));
    picture
}

fn is_near(pixel: Rgb<u8>, expected: Rgb<u8>) -> bool {
    pixel
        .0
        .iter()
        .zip(expected.0)
        .all(|(a, b)| a.abs_diff(b) < 30)
}

#[test]
fn a_large_photo_is_made_small_in_its_proportions() {
    let preview = photo_preview(&jpeg(&halves(1600, 1000))).unwrap();
    assert_eq!((preview.width, preview.height), (800, 500));
    assert_eq!(preview.format, ImageFormat::Jpeg);
    let picture = pixels(&preview);
    assert!(is_near(*picture.get_pixel(100, 250), LEFT));
    assert!(is_near(*picture.get_pixel(700, 250), RIGHT));
}

#[test]
fn a_small_one_keeps_its_size() {
    let preview = photo_preview(&jpeg(&halves(40, 20))).unwrap();
    assert_eq!((preview.width, preview.height), (40, 20));
}

/// Phones store photos as the sensor saw them and say how to turn them.
#[test]
fn a_photo_is_turned_upright_and_its_metadata_dropped() {
    let turned = with_exif_orientation(&jpeg(&halves(80, 40)), 6);
    let preview = photo_preview(&turned).unwrap();
    assert_eq!((preview.width, preview.height), (40, 80));
    let picture = pixels(&preview);
    assert!(is_near(*picture.get_pixel(20, 10), LEFT), "a quarter turn");
    assert!(is_near(*picture.get_pixel(20, 70), RIGHT));
    assert!(!preview.bytes.windows(6).any(|part| part == b"secret"));
}

#[test]
fn a_see_through_picture_stays_see_through() {
    let mut bytes = Vec::new();
    RgbaImage::from_pixel(8, 8, Rgba([10, 20, 30, 0]))
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    let preview = photo_preview(&bytes).unwrap();
    assert_eq!(preview.format, ImageFormat::Png);
    let drawn = image::load_from_memory(&preview.bytes).unwrap().to_rgba8();
    assert_eq!(drawn.get_pixel(0, 0).0[3], 0);
}

#[test]
fn gif_and_webp_are_drawn_too() {
    let picture = halves(16, 8);
    let mut gif = Cursor::new(Vec::new());
    DynamicImage::from(picture.clone())
        .write_to(&mut gif, image::ImageFormat::Gif)
        .unwrap();
    let mut webp = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
        .write_image(picture.as_raw(), 16, 8, ExtendedColorType::Rgb8)
        .unwrap();
    for bytes in [gif.into_inner(), webp] {
        let preview = photo_preview(&bytes).unwrap();
        assert_eq!((preview.width, preview.height), (16, 8));
    }
}

/// A PNG of a few bytes that claims 60 000 by 60 000 pixels: refused by
/// its header, before any memory is taken for it.
#[test]
fn a_picture_with_too_many_pixels_is_refused() {
    let mut bytes = Vec::new();
    halves(8, 8)
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    let side = 60_000_u32.to_be_bytes();
    bytes[16..20].copy_from_slice(&side);
    bytes[20..24].copy_from_slice(&side);
    let checksum = crc32(&bytes[12..29]).to_be_bytes();
    bytes[29..33].copy_from_slice(&checksum);
    assert_eq!(photo_preview(&bytes), None);
}

/// The header of a JPEG that claims `side` by `side` pixels, whose frame
/// starts with `marker` (0xC0: baseline, 0xC2: progressive).
fn claiming(marker: u8, side: u16) -> Vec<u8> {
    let mut bytes = jpeg(&halves(64, 64));
    let frame = bytes.windows(2).position(|pair| pair == [0xFF, 0xC0]);
    let frame = frame.unwrap();
    bytes[frame + 1] = marker;
    bytes[frame + 5..frame + 7].copy_from_slice(&side.to_be_bytes());
    bytes[frame + 7..frame + 9].copy_from_slice(&side.to_be_bytes());
    bytes
}

/// Large photos of phones are baseline; a progressive one needs more memory
/// than its pixels.
#[test]
fn a_progressive_jpeg_has_a_lower_limit() {
    let decodes = |bytes: &[u8]| {
        // `Ok(None)` is the refusal by size; a cut-off picture is an error
        // or a grey rest.
        !matches!(decode(bytes, image::ImageFormat::Jpeg), Ok(None))
    };
    assert!(decodes(&claiming(0xC0, 7_000)));
    assert!(!decodes(&claiming(0xC2, 7_000)));
    assert!(decodes(&claiming(0xC2, 1_000)));
    assert!(!decodes(&claiming(0xC0, 10_000)));
}

#[test]
fn what_is_no_picture_or_is_cut_short_is_refused() {
    let whole = jpeg(&halves(64, 64));
    for bytes in [
        &b"%PDF-1.7"[..],
        b"",
        b"\xff\xd8\xff",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        &whole[..20],
    ] {
        assert_eq!(photo_preview(bytes), None);
    }
}

/// The checksum of a PNG chunk.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |mut crc, byte| {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 * (crc & 1));
        }
        crc
    })
}
