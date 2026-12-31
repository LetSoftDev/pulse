//! Cleaning a message's HTML for "Show original" (spec §3.2, ADR 0014).
//!
//! Two steps: the HTML is built into a tree under a budget and written
//! back out (`html_budget.rs`), so `ammonia`'s own parse costs what was
//! budgeted; then `ammonia` cleans that with the allow-list below. What
//! is left is shown in a sandboxed frame (no scripts) whose CSP blocks
//! remote content unless the user allowed images: the sanitizer, the
//! sandbox and the CSP each stop scripts and remote loads on their own.
//!
//! The policy:
//! - tags: `ammonia`'s defaults (text, lists, tables, images, links; no
//!   script, style, form, frame, object, `meta`, `link` or `base`), plus
//!   the `font` and `tfoot` newsletters use; `script`, `style`, `title`
//!   and `noscript` are removed with their text (`noscript` is raw text
//!   to `ammonia`'s parser, so its markup would show as text);
//! - attributes: `style` (only the CSS properties of
//!   [`STYLE_PROPERTIES`], none of which can load anything) and the
//!   presentational ones tables are laid out with; no `id` or `class`,
//!   so nothing in the mail can target the frame's own markup;
//! - links: `http`, `https` and `mailto` only, with
//!   `rel="noopener noreferrer"`; relative URLs are removed (there is no
//!   base to resolve them against);
//! - images (`img src`, and the `background` attribute of tables): `http`
//!   and `https` only with [`RemoteImages::Allowed`], and `cid:` as a
//!   `data:` URL of the message's own picture when it was given
//!   (`image_urls.rs`); otherwise they are removed and counted. The mail's
//!   own `data:` images were never stored. Tracking pictures are gone
//!   before, even with [`RemoteImages::Allowed`] (`trackers.rs`).

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use ammonia::{Builder, UrlRelative};
use pulse_core::model::{CleanHtml, EmbeddedImages, RemoteImages};

use crate::MimeError;
use crate::html_budget::{HtmlRefused, bounded_html};
use crate::html_limits::within_size;
use crate::html_write::Written;
use crate::image_urls::ImageUrls;

/// Tags added to `ammonia`'s defaults.
const EXTRA_TAGS: [&str; 2] = ["font", "tfoot"];

/// Attributes kept on every allowed tag, besides `ammonia`'s `lang` and
/// `title`: the ones mail is laid out with.
const PRESENTATION_ATTRIBUTES: [&str; 12] = [
    "style",
    "dir",
    "align",
    "valign",
    "width",
    "height",
    "bgcolor",
    "color",
    "border",
    "cellpadding",
    "cellspacing",
    "nowrap",
];

/// Tags whose `background` attribute is an image URL, kept like `img src`.
const BACKGROUND_TAGS: [&str; 7] = ["table", "thead", "tbody", "tfoot", "tr", "td", "th"];

/// The URL schemes a link may have.
const LINK_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The scheme of the message's own pictures. `ammonia` lets it through, so
/// that [`ImageUrls`] can replace it; [`shown_value`] refuses it in links.
const EMBEDDED_SCHEME: &str = "cid";

/// The CSS properties a `style` attribute keeps. None takes a URL, so no
/// style can load anything: `background`, `background-image`,
/// `list-style`, `list-style-image`, `content`, `cursor` and
/// `border-image*` are left out (`background-color` is the safe part of
/// `background`). Names are compared as written, after CSS escapes:
/// `BACKGROUND` or `back\ground` is not on the list either way.
///
/// Nothing that lays a box over others (`position`, `z-index`, `transform`,
/// `opacity`, `float`): on paper, Pulse's lines about the sender stand above
/// the mail in one document (ADR 0014, "Printing").
const STYLE_PROPERTIES: [&str; 64] = [
    "color",
    "background-color",
    "font",
    "font-family",
    "font-size",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-weight",
    "text-align",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-indent",
    "text-overflow",
    "text-shadow",
    "text-transform",
    "line-height",
    "letter-spacing",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-color",
    "border-style",
    "border-width",
    "border-top-color",
    "border-top-style",
    "border-top-width",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-bottom-color",
    "border-bottom-style",
    "border-bottom-width",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-collapse",
    "border-spacing",
    "width",
    "height",
    "max-width",
    "min-width",
    "display",
    "vertical-align",
    "white-space",
    "word-break",
    "direction",
    "list-style-type",
    "text-wrap",
];

/// `html` cleaned for showing: built within the budget, then cleaned
/// with the policy above. [`MimeError::HtmlTooComplex`] when it is over
/// [`MAX_HTML_BYTES`](crate::MAX_HTML_BYTES) without its `data:` URLs, or
/// too complex to build within the budget
/// ([`MAX_HTML_ELEMENTS`](crate::MAX_HTML_ELEMENTS) and the rest).
///
/// CPU work on untrusted input that can take a second or two: run it off
/// the async threads ([`MailCodec`](crate::MailCodec) does).
pub fn clean_html(
    html: &str,
    remote: RemoteImages,
    embedded: EmbeddedImages,
) -> Result<CleanHtml, MimeError> {
    clean_with(html, ImageUrls::new(remote, embedded), bounded_html)
}

/// [`clean_html`], with `bound` building and writing out the tree.
pub(crate) fn clean_with(
    html: &str,
    images: ImageUrls,
    bound: impl FnOnce(&str) -> Result<Written, HtmlRefused>,
) -> Result<CleanHtml, MimeError> {
    let html = within_size(html).ok_or(MimeError::HtmlTooComplex)?;
    let written = bound(&html).map_err(|HtmlRefused::TooComplex| MimeError::HtmlTooComplex)?;
    Ok(clean_written(&written, images))
}

/// `ammonia` with Pulse's policy over HTML the budget wrote out.
pub(crate) fn clean_written(written: &Written, images: ImageUrls) -> CleanHtml {
    let images = Arc::new(images);
    let html = policy(Arc::clone(&images)).clean(&written.html).to_string();
    CleanHtml::new(html, images.remote_removed())
        .with_trackers_removed(written.trackers)
        .with_embedded_missing(images.embedded_missing())
}

/// The `ammonia` policy; `images` decides about each image.
fn policy(images: Arc<ImageUrls>) -> Builder<'static> {
    let mut schemes = HashSet::from(LINK_SCHEMES);
    schemes.insert(EMBEDDED_SCHEME);
    let mut builder = Builder::default();
    builder
        .add_tags(&EXTRA_TAGS)
        .add_clean_content_tags(&["title", "noscript"])
        .add_generic_attributes(&PRESENTATION_ATTRIBUTES)
        .add_tag_attributes("font", &["face", "size"])
        .url_schemes(schemes)
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .filter_style_properties(HashSet::from(STYLE_PROPERTIES))
        .attribute_filter(move |element, attribute, value| {
            shown_value(element, attribute, value, &images)
        });
    for tag in &BACKGROUND_TAGS {
        builder.add_tag_attributes(tag, &["background"]);
    }
    builder
}

/// The value to show for an attribute `ammonia` allowed; `None` removes
/// it. `ammonia` already checks the scheme of `href` and `src` (as a
/// browser parses it); this checks again, after removing every ASCII
/// control and space character, and checks `background`, which `ammonia`
/// does not know as a URL. It is also called for the attributes of
/// elements `ammonia` removes, so only allowed elements count images.
fn shown_value<'v>(
    element: &str,
    attribute: &str,
    value: &'v str,
    images: &ImageUrls,
) -> Option<Cow<'v, str>> {
    match attribute {
        "src" if element == "img" => images.shown(value),
        "background" if BACKGROUND_TAGS.contains(&element) => images.shown(value),
        "src" | "background" => None,
        "href" | "cite" => scheme_of(value)
            .is_some_and(|s| LINK_SCHEMES.contains(&s.as_str()))
            .then_some(Cow::Borrowed(value)),
        _ => Some(Cow::Borrowed(value)),
    }
}

/// The scheme of `url` in lower case, read after removing every ASCII
/// control and space character (stricter than a browser, which removes
/// only tabs and line breaks inside a URL); `None` for a relative URL.
pub(crate) fn scheme_of(url: &str) -> Option<String> {
    let mut scheme = String::new();
    for c in url
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_ascii_whitespace())
    {
        match c {
            ':' => {
                return scheme
                    .starts_with(|c: char| c.is_ascii_alphabetic())
                    .then_some(scheme);
            }
            c if c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.') => {
                scheme.push(c.to_ascii_lowercase());
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_are_read_as_a_browser_would_at_least() {
        assert_eq!(scheme_of("HTTPS://a.example").as_deref(), Some("https"));
        assert_eq!(
            scheme_of(" java\tscr\u{1}ipt:x").as_deref(),
            Some("javascript")
        );
        assert_eq!(
            scheme_of("mailto:anna@pulse.example").as_deref(),
            Some("mailto")
        );
        assert_eq!(scheme_of("/a:b"), None);
        assert_eq!(scheme_of("//a.example/x"), None);
        assert_eq!(scheme_of("1http:x"), None);
        assert_eq!(scheme_of(":x"), None);
        assert_eq!(scheme_of("no-colon"), None);
    }

    #[test]
    fn background_on_other_elements_is_not_counted() {
        let images = ImageUrls::new(RemoteImages::Blocked, EmbeddedImages::default());
        for url in ["https://img.example/a.png", "cid:a@pulse.example"] {
            assert_eq!(shown_value("iframe", "src", url, &images), None);
            assert_eq!(shown_value("div", "background", url, &images), None);
        }
        assert_eq!((images.remote_removed(), images.embedded_missing()), (0, 0));
        for url in ["https://img.example/a.png", "cid:a@pulse.example"] {
            assert_eq!(shown_value("td", "background", url, &images), None);
        }
        assert_eq!((images.remote_removed(), images.embedded_missing()), (1, 1));
    }
}
