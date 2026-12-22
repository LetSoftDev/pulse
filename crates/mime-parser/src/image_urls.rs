//! Which images a cleaned original keeps, and how many it leaves out
//! (ADR 0014). `sanitize.rs` asks for every image URL of the HTML.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use pulse_core::model::{EmbeddedImage, EmbeddedImages, RemoteImages};

use crate::cid::spellings;
use crate::embedded::MAX_EMBEDDED_BYTES;
use crate::sanitize::scheme_of;

/// The image policy for one message, and its counts. Atomics because
/// `ammonia` wants a `Sync` filter; one thread uses it.
pub(crate) struct ImageUrls {
    remote: RemoteImages,
    embedded: EmbeddedImages,
    remote_removed: AtomicU32,
    embedded_missing: AtomicU32,
    /// Picture bytes written into the HTML so far. A picture counts every
    /// time it is shown: one logo in a thousand cells is a thousand copies.
    embedded_bytes: AtomicUsize,
}

impl ImageUrls {
    pub(crate) fn new(remote: RemoteImages, embedded: EmbeddedImages) -> Self {
        Self {
            remote,
            embedded,
            remote_removed: AtomicU32::new(0),
            embedded_missing: AtomicU32::new(0),
            embedded_bytes: AtomicUsize::new(0),
        }
    }

    /// The URL to show for `url`: itself when remote images are allowed, a
    /// `data:` URL for one of the message's own pictures. `None` leaves
    /// the image out, and counts it if the user could want it.
    pub(crate) fn shown<'v>(&self, url: &'v str) -> Option<Cow<'v, str>> {
        match scheme_of(url).as_deref() {
            Some("http" | "https") => {
                if self.remote == RemoteImages::Allowed {
                    return Some(Cow::Borrowed(url));
                }
                self.remote_removed.fetch_add(1, Ordering::Relaxed);
                None
            }
            Some("cid") => {
                let shown = self.find(url).and_then(|image| self.data_url(image));
                if shown.is_none() {
                    self.embedded_missing.fetch_add(1, Ordering::Relaxed);
                }
                shown.map(Cow::Owned)
            }
            _ => None,
        }
    }

    /// Remote images left out because they are blocked.
    pub(crate) fn remote_removed(&self) -> u32 {
        self.remote_removed.load(Ordering::Relaxed)
    }

    /// The message's own pictures left out.
    pub(crate) fn embedded_missing(&self) -> u32 {
        self.embedded_missing.load(Ordering::Relaxed)
    }

    fn find(&self, url: &str) -> Option<&EmbeddedImage> {
        let (_, id) = url.trim().split_once(':')?;
        spellings(id).iter().find_map(|id| self.embedded.find(id))
    }

    /// `image` as a `data:` URL, unless the document would then hold more
    /// than [`MAX_EMBEDDED_BYTES`] of pictures.
    fn data_url(&self, image: &EmbeddedImage) -> Option<String> {
        let total = self.embedded_bytes.load(Ordering::Relaxed) + image.bytes.len();
        if total > MAX_EMBEDDED_BYTES {
            return None;
        }
        self.embedded_bytes.store(total, Ordering::Relaxed);
        let mut url = format!("data:{};base64,", image.format.mime_type());
        STANDARD.encode_string(&image.bytes, &mut url);
        Some(url)
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::ImageFormat;

    use super::*;

    fn with_picture(bytes: usize) -> ImageUrls {
        let picture = EmbeddedImage {
            content_id: "a@pulse.example".into(),
            format: ImageFormat::Gif,
            bytes: vec![0; bytes],
        };
        ImageUrls::new(RemoteImages::Blocked, EmbeddedImages::new(vec![picture]))
    }

    #[test]
    fn a_picture_is_found_in_either_spelling() {
        let images = with_picture(3);
        for url in ["cid:a@pulse.example", " CID:a%40pulse.example"] {
            assert_eq!(
                images.shown(url).as_deref(),
                Some("data:image/gif;base64,AAAA"),
                "{url}"
            );
        }
        assert_eq!(images.shown("cid:b@pulse.example"), None);
        assert_eq!(images.embedded_missing(), 1);
    }

    /// One picture shown again and again stops at the byte limit.
    #[test]
    fn copies_count_towards_the_limit() {
        let images = with_picture(MAX_EMBEDDED_BYTES / 2);
        let shown = (0..5).filter_map(|_| images.shown("cid:a@pulse.example"));
        assert_eq!(shown.count(), 2);
        assert_eq!(images.embedded_missing(), 3);
    }

    #[test]
    fn other_schemes_are_left_out_uncounted() {
        let images = with_picture(3);
        for url in ["data:image/gif;base64,AAAA", "javascript:x", "logo.png"] {
            assert_eq!(images.shown(url), None, "{url}");
        }
        assert_eq!((images.remote_removed(), images.embedded_missing()), (0, 0));
    }
}
