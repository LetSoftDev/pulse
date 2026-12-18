//! A message's HTML made safe to show ("Show original", spec §3.2,
//! ADR 0014), and the user's choice about remote images in it.

use std::fmt;

/// Whether remote images may load in a shown original. Blocked unless the
/// user asks for this message, this time (they tell the sender the mail
/// was read, and from where).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoteImages {
    /// Remote images are left out, and counted.
    #[default]
    Blocked,
    /// `http` and `https` images stay.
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
}

impl fmt::Debug for CleanHtml {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanHtml")
            .field("bytes", &self.html.len())
            .field("remote_images_removed", &self.remote_images_removed)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_the_length_only() {
        let clean = CleanHtml::new("<p>Budget for Anna</p>".into(), 2);
        let shown = format!("{clean:?}");
        assert_eq!(shown, "CleanHtml { bytes: 22, remote_images_removed: 2 }");
        assert!(!shown.contains("Anna"));
    }

    #[test]
    fn remote_images_are_blocked_by_default() {
        assert_eq!(RemoteImages::default(), RemoteImages::Blocked);
    }
}
