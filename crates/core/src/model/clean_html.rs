//! A message's HTML made safe to show ("Show original", spec §3.2,
//! ADR 0014), and the user's choice about remote images in it.

use std::fmt;

/// Whether remote images may load in a shown original. Blocked unless the
/// user asks, for this message or for everything its sender sends (they
/// tell the sender the mail was read, and from where).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoteImages {
    /// Remote images are left out, and counted.
    #[default]
    Blocked,
    /// `http` and `https` images stay, but for tracking pictures.
    Allowed,
}

/// HTML that went through the sanitizer
/// ([`MimeCodec::clean_html`](crate::ports::MimeCodec::clean_html)): safe
/// to show in a sandboxed frame.
///
/// `Debug` shows the length only: the HTML is mail content.
#[derive(Clone, PartialEq, Eq)]
pub struct CleanHtml {
    html: String,
    remote_images_removed: u32,
    trackers_removed: u32,
    embedded_images_missing: u32,
}

impl CleanHtml {
    /// HTML the codec cleaned, and how many remote images it left out.
    /// Only a sanitizer should call this: the type promises the HTML is
    /// safe to show.
    #[must_use]
    pub fn new(html: String, remote_images_removed: u32) -> Self {
        Self {
            html,
            remote_images_removed,
            trackers_removed: 0,
            embedded_images_missing: 0,
        }
    }

    /// The same HTML, without the `removed` tracking pictures it had.
    #[must_use]
    pub fn with_trackers_removed(self, removed: u32) -> Self {
        Self {
            trackers_removed: removed,
            ..self
        }
    }

    /// The same HTML, in which `missing` embedded pictures are not shown.
    #[must_use]
    pub fn with_embedded_missing(self, missing: u32) -> Self {
        Self {
            embedded_images_missing: missing,
            ..self
        }
    }

    /// The cleaned HTML.
    #[must_use]
    pub fn html(&self) -> &str {
        &self.html
    }

    /// How many remote images were left out because they were
    /// [`RemoteImages::Blocked`]: the UI offers to load them when this is
    /// not zero.
    #[must_use]
    pub fn remote_images_removed(&self) -> u32 {
        self.remote_images_removed
    }

    /// How many tracking pictures were left out: remote images a pixel or two
    /// large, or hidden. They never load, and are not among
    /// [`Self::remote_images_removed`]. None found does not mean that nothing
    /// tracks: any remote image can.
    #[must_use]
    pub fn trackers_removed(&self) -> u32 {
        self.trackers_removed
    }

    /// In how many places a picture the message carries inside itself
    /// (`cid:`) is left out: it was not given to the codec, or cannot be
    /// shown. A picture used twice counts twice, like a remote one.
    #[must_use]
    pub fn embedded_images_missing(&self) -> u32 {
        self.embedded_images_missing
    }
}

impl fmt::Debug for CleanHtml {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanHtml")
            .field("bytes", &self.html.len())
            .field("remote_images_removed", &self.remote_images_removed)
            .field("trackers_removed", &self.trackers_removed)
            .field("embedded_images_missing", &self.embedded_images_missing)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_the_length_only() {
        let clean = CleanHtml::new("<p>Budget for Anna</p>".into(), 2).with_embedded_missing(1);
        let shown = format!("{clean:?}");
        assert_eq!(
            shown,
            "CleanHtml { bytes: 22, remote_images_removed: 2, trackers_removed: 0, embedded_images_missing: 1 }"
        );
        assert!(!shown.contains("Anna"));
    }

    #[test]
    fn remote_images_are_blocked_by_default() {
        assert_eq!(RemoteImages::default(), RemoteImages::Blocked);
    }
}
