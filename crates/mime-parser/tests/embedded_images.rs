//! The pictures a message carries for its own HTML, from the raw message
//! to the cleaned original (ADR 0014).

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::Timestamp;
use pulse_core::model::{EmbeddedImages, ImageFormat, RemoteImages};
use pulse_mime::{
    MAX_EMBEDDED_BYTES, MAX_EMBEDDED_IMAGES, clean_html, embedded_images, parse_message,
};

fn fixture() -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/embedded_images.eml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// What was found: Content-IDs, formats and sizes.
fn found(images: &EmbeddedImages) -> Vec<(&str, ImageFormat, usize)> {
    images
        .iter()
        .map(|image| (image.content_id.as_str(), image.format, image.bytes.len()))
        .collect()
}

/// The format comes from the bytes, not from the declared type; SVG and
/// pictures the HTML does not show are not taken.
#[test]
fn shown_pictures_are_found() {
    assert_eq!(
        found(&embedded_images(&fixture()).unwrap()),
        [
            ("one@pulse.example", ImageFormat::Png, 70),
            ("two@pulse.example", ImageFormat::Gif, 42),
        ]
    );
}

#[test]
fn shown_pictures_are_written_into_the_original() {
    let raw = fixture();
    let html = parse_message(&raw, Timestamp::from_millis(0))
        .unwrap()
        .body_html
        .unwrap();

    let before = clean_html(&html, RemoteImages::Blocked, EmbeddedImages::default()).unwrap();
    assert_eq!(before.embedded_images_missing(), 4);

    let images = embedded_images(&raw).unwrap();
    let after = clean_html(&html, RemoteImages::Blocked, images).unwrap();
    let shown = after.html();
    assert!(
        shown.contains("<img src=\"data:image/png;base64,iVBORw0KGgo"),
        "{shown}"
    );
    assert!(
        shown.contains("background=\"data:image/gif;base64,R0lGOD"),
        "{shown}"
    );
    assert!(!shown.contains("cid:") && !shown.contains("svg"), "{shown}");
    assert_eq!(
        after.embedded_images_missing(),
        2,
        "the SVG and the absent one"
    );
    assert_eq!(after.remote_images_removed(), 0);
}

/// A picture the HTML names in the percent-encoded spelling belongs to the
/// HTML, not to the chat's list of files; one it does not show is a file.
#[test]
fn shown_pictures_are_not_attachments() {
    let message = parse_message(&fixture(), Timestamp::from_millis(0)).unwrap();
    let names: Vec<_> = message.attachments.iter().map(|a| &a.file_name).collect();
    assert_eq!(names, ["unused.gif"]);
}

/// A message showing `sizes.len()` GIFs of `sizes` bytes.
fn with_pictures(sizes: &[usize]) -> Vec<u8> {
    let mut raw = b"From: anna@pulse.example\r\n\
        Content-Type: multipart/related; boundary=XX\r\n\r\n\
        --XX\r\nContent-Type: text/html\r\n\r\n"
        .to_vec();
    for index in 0..sizes.len() {
        raw.extend(format!("<img src=\"cid:p{index}\">").bytes());
    }
    for (index, size) in sizes.iter().enumerate() {
        raw.extend(
            format!("\r\n--XX\r\nContent-Type: image/gif\r\nContent-ID: <p{index}>\r\n\r\n")
                .bytes(),
        );
        let start = raw.len();
        raw.extend(b"GIF89a");
        raw.resize(start + size, b'x');
    }
    raw.extend(b"\r\n--XX--\r\n");
    raw
}

/// The picture that does not fit is skipped, the small one after it is not.
#[test]
fn pictures_past_the_byte_limit_are_skipped() {
    let raw = with_pictures(&[MAX_EMBEDDED_BYTES - 100, 200, 50]);
    let images = embedded_images(&raw).unwrap();
    let ids: Vec<_> = images.iter().map(|i| i.content_id.as_str()).collect();
    assert_eq!(ids, ["p0", "p2"]);
}

#[test]
fn the_number_of_pictures_is_limited() {
    let raw = with_pictures(&vec![10; MAX_EMBEDDED_IMAGES + 5]);
    assert_eq!(
        embedded_images(&raw).unwrap().iter().count(),
        MAX_EMBEDDED_IMAGES
    );
}
