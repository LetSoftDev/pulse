//! The document of an original's sandboxed frame (spec §3.2, ADR 0014).
//!
//! Three independent layers keep the mail inert: the core's sanitizer,
//! the frame's empty `sandbox` (no scripts, a unique origin), and the
//! Content-Security-Policy here, which lets nothing load but `data:`
//! images and inline styles unless the user loads remote images for this
//! message, this time (plan U30).

use pulse_core::model::RemoteImages;
use pulse_core::views::OriginalView;
use pulse_core::{CoreError, CoreResult};

use crate::i18n::{Strings, error_text};

/// What the original's pane shows. No `Debug`: it holds the mail's HTML.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OriginalScreen {
    /// The frame's document; `None` when there is nothing to frame.
    pub document: Option<String>,
    /// Why there is no frame: too large, too complex, or an error.
    pub note: Option<String>,
    /// How many remote images were left out (*Load remote images*).
    pub remote_removed: u32,
}

/// The frame's policy while remote images are blocked. There is no
/// `script-src`, so `default-src 'none'` forbids scripts too.
pub const CSP_BLOCKED: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// The frame's policy once the user loads remote images: only `img-src`
/// changes.
pub const CSP_ALLOWED: &str = "default-src 'none'; img-src data: http: https:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// The frame's policy for `images`.
#[must_use]
pub fn csp(images: RemoteImages) -> &'static str {
    match images {
        RemoteImages::Blocked => CSP_BLOCKED,
        RemoteImages::Allowed => CSP_ALLOWED,
    }
}

/// The pane for what the core returned for `images`. HTML too large to
/// keep, or too complex to clean (`Validation`), gets a note that offers
/// *Save original* instead.
#[must_use]
pub fn original_screen(
    loaded: &CoreResult<OriginalView>,
    images: RemoteImages,
    s: &Strings,
) -> OriginalScreen {
    let view = match loaded {
        Ok(view) => view,
        Err(CoreError::Validation(_)) => return noted(s.original_too_complex),
        Err(error) => return noted(error_text(s, error).headline),
    };
    let remote_removed = match view {
        OriginalView::Html(clean) => clean.remote_images_removed(),
        OriginalView::Text(_) | OriginalView::Omitted => 0,
    };
    match frame_document(view, images) {
        Some(document) => OriginalScreen {
            document: Some(document),
            note: None,
            remote_removed,
        },
        None => noted(s.original_too_large),
    }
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
    let body = match view {
        // Already cleaned by the core (`MimeCodec::clean_html`).
        OriginalView::Html(clean) => clean.html().to_owned(),
        OriginalView::Text(text) => format!(
            "<pre style=\"white-space:pre-wrap;font:inherit;margin:0\">{}</pre>",
            escape(text)
        ),
        OriginalView::Omitted => return None,
    };
    Some(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\
         <meta name=\"color-scheme\" content=\"light\"></head><body>{body}</body></html>",
        csp(images)
    ))
}

/// `text` with the characters that start markup escaped.
fn escape(text: &str) -> String {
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
