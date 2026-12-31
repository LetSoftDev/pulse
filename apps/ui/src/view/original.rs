//! The document of an original's sandboxed frame (spec §3.2, ADR 0014).
//!
//! Three independent layers keep the mail inert: the core's sanitizer,
//! the frame's empty `sandbox` (no scripts, a unique origin), and the
//! Content-Security-Policy here, which lets nothing load but `data:`
//! images and inline styles unless the user loads remote images for this
//! message, or for everything its sender sends (plan U30).

use pulse_core::model::{CleanHtml, RemoteImages};
use pulse_core::views::{OriginalView, SenderImages};
use pulse_core::{CoreError, CoreResult};

use crate::i18n::{Strings, error_text};

/// What the original's pane shows. No `Debug`: it holds the mail's HTML.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OriginalScreen {
    /// The frame's document; `None` when there is nothing to frame.
    pub document: Option<String>,
    /// Why there is no frame: too large, too complex, or an error.
    pub note: Option<String>,
    /// What to say about the remote images.
    pub remote: Option<RemoteNote>,
    /// What to say about the pictures inside the message.
    pub pictures: Option<PicturesNote>,
}

/// The line about an original's remote images, and what it offers.
/// `sender` is `None` when there is nobody to remember a choice for. No
/// `Debug`: it holds an address.
#[derive(Clone, PartialEq, Eq)]
pub enum RemoteNote {
    /// Some were left out that can load: *Load remote images*, *Always
    /// from …*.
    Blocked {
        /// How many were left out, the trackers included.
        count: u32,
        /// How many of them are tracking images, which never load.
        trackers: u32,
        /// Who sent the message.
        sender: Option<String>,
    },
    /// Only tracking images were left out, and there is no choice to offer.
    Trackers {
        /// How many.
        count: u32,
    },
    /// Loaded for this message, this time: *Always from …*.
    Loaded {
        /// How many tracking images were left out all the same.
        trackers: u32,
        /// Who sent the message.
        sender: String,
    },
    /// Loaded because the user chose so for the sender: *Stop loading*.
    Remembered {
        /// How many tracking images were left out all the same.
        trackers: u32,
        /// Who sent the message.
        sender: String,
    },
}

/// Where fetching the pictures inside the message (`cid:`) stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pictures {
    /// Not started: the original may show none.
    #[default]
    NotAsked,
    /// On their way from the user's mail server.
    Loading,
    /// Here, as far as they can be shown.
    Loaded,
    /// The server could not be asked.
    Failed,
}

/// The line about the pictures inside the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PicturesNote {
    /// The text.
    pub text: String,
    /// Whether to offer *Try again*.
    pub retry: bool,
}

/// The frame's policy while remote images are blocked. There is no
/// `script-src`, so `default-src 'none'` forbids scripts too.
pub const CSP_BLOCKED: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// The frame's policy once the user loads remote images: only `img-src`
/// changes. An `http:` picture is asked for over `https:`, so nobody on the
/// way sees which mail is read.
pub const CSP_ALLOWED: &str = "default-src 'none'; img-src data: https:; upgrade-insecure-requests; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// The frame's policy for `images`.
#[must_use]
pub fn csp(images: RemoteImages) -> &'static str {
    match images {
        RemoteImages::Blocked => CSP_BLOCKED,
        RemoteImages::Allowed => CSP_ALLOWED,
    }
}

/// How many pictures inside the message `loaded` leaves out.
#[must_use]
pub fn embedded_missing(loaded: &CoreResult<OriginalView>) -> u32 {
    match loaded {
        Ok(OriginalView::Html(clean)) => clean.embedded_images_missing(),
        _ => 0,
    }
}

/// The pane for what the core returned for `images`, given the choice for
/// its sender, while the pictures inside the message are at `pictures`.
/// HTML too large to keep, or too complex to clean (`Validation`), gets a
/// note that offers *Save original* instead.
#[must_use]
pub fn original_screen(
    loaded: &CoreResult<OriginalView>,
    images: RemoteImages,
    sender: Option<&SenderImages>,
    pictures: Pictures,
    s: &Strings,
) -> OriginalScreen {
    let view = match loaded {
        Ok(view) => view,
        Err(CoreError::Validation(_)) => return noted(s.original_too_complex),
        Err(error) => return noted(error_text(s, error).headline),
    };
    let remote = match view {
        OriginalView::Html(clean) => remote_note(clean, images, sender),
        OriginalView::Text(_) | OriginalView::Omitted => None,
    };
    match frame_document(view, images) {
        Some(document) => OriginalScreen {
            document: Some(document),
            note: None,
            remote,
            pictures: pictures_note(embedded_missing(loaded), pictures, s),
        },
        None => noted(s.original_too_large),
    }
}

/// The line about the remote images of `clean`.
fn remote_note(
    clean: &CleanHtml,
    images: RemoteImages,
    sender: Option<&SenderImages>,
) -> Option<RemoteNote> {
    let address = |choice: &SenderImages| choice.sender.as_str().to_owned();
    let (removed, trackers) = (clean.remote_images_removed(), clean.trackers_removed());
    match (images, sender) {
        (RemoteImages::Blocked, _) if removed > 0 => Some(RemoteNote::Blocked {
            count: removed + trackers,
            trackers,
            sender: sender.map(address),
        }),
        (RemoteImages::Allowed, Some(choice)) => Some(match choice.images {
            RemoteImages::Allowed => RemoteNote::Remembered {
                trackers,
                sender: address(choice),
            },
            RemoteImages::Blocked => RemoteNote::Loaded {
                trackers,
                sender: address(choice),
            },
        }),
        _ => (trackers > 0).then_some(RemoteNote::Trackers { count: trackers }),
    }
}

/// The line for `missing` pictures; `None` when none is missing.
fn pictures_note(missing: u32, pictures: Pictures, s: &Strings) -> Option<PicturesNote> {
    let (text, retry) = match pictures {
        _ if missing == 0 => return None,
        Pictures::NotAsked | Pictures::Loading => (s.pictures_loading.to_owned(), false),
        Pictures::Failed => (s.pictures_failed.to_owned(), true),
        Pictures::Loaded => ((s.pictures_missing)(missing), false),
    };
    Some(PicturesNote { text, retry })
}

/// A pane with no frame, only `note`.
fn noted(note: &str) -> OriginalScreen {
    OriginalScreen {
        note: Some(note.to_owned()),
        ..OriginalScreen::default()
    }
}

/// The whole document of the frame (its `srcdoc`): Pulse's head, then the
/// cleaned HTML, or the text escaped in a `pre`. `None` when the HTML was
/// too large to keep ([`OriginalView::Omitted`]). No colour values: the
/// frame cannot read the app's tokens, and the light paper the pane puts
/// behind it is what mail is written for.
#[must_use]
pub fn frame_document(view: &OriginalView, images: RemoteImages) -> Option<String> {
    Some(document(images, "", &body(view)?))
}

/// What stands in the body of a document that shows `view`.
pub(super) fn body(view: &OriginalView) -> Option<String> {
    Some(match view {
        // Already cleaned by the core (`MimeCodec::clean_html`).
        OriginalView::Html(clean) => clean.html().to_owned(),
        OriginalView::Text(text) => format!(
            "<pre style=\"white-space:pre-wrap;font:inherit;margin:0\">{}</pre>",
            escape(text)
        ),
        OriginalView::Omitted => return None,
    })
}

/// A document that loads nothing but what [`csp`] lets it, with `extra` in
/// its head.
pub(super) fn document(images: RemoteImages, extra: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\
         <meta name=\"color-scheme\" content=\"light\">{extra}</head><body>{body}</body></html>",
        csp(images)
    )
}

/// `text` with the characters that start markup escaped.
pub(super) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
#[path = "original_tests.rs"]
mod tests;
