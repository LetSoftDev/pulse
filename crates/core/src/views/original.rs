//! What "Show original" shows (spec §3.2, ADR 0014).

use std::fmt;

use crate::model::CleanHtml;

/// What "Show original" shows (spec §3.2).
///
/// `Debug` shows the kind and sizes only: the HTML and the text are mail
/// content.
#[derive(Clone, PartialEq, Eq)]
pub enum OriginalView {
    /// Cleaned HTML, and how many remote images were left out.
    Html(CleanHtml),
    /// The message has no stored HTML (plain text mail): its whole text,
    /// new text then quote, to show as text.
    Text(String),
    /// The HTML was too large to keep
    /// ([`Message::html_omitted`](crate::model::Message::html_omitted)):
    /// offer *Save original*.
    Omitted,
}

impl fmt::Debug for OriginalView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // CleanHtml's own Debug shows the length and the count only.
            Self::Html(clean) => f.debug_tuple("Html").field(clean).finish(),
            Self::Text(text) => f.debug_struct("Text").field("bytes", &text.len()).finish(),
            Self::Omitted => f.write_str("Omitted"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_the_kind_and_sizes_only() {
        let html = OriginalView::Html(CleanHtml::new("<p>Budget for Anna</p>".into(), 2));
        let text = OriginalView::Text("Budget for Anna".into());

        assert_eq!(
            format!("{html:?}"),
            "Html(CleanHtml { bytes: 22, remote_images_removed: 2, trackers_removed: 0, embedded_images_missing: 0 })"
        );
        assert_eq!(format!("{text:?}"), "Text { bytes: 15 }");
        assert_eq!(format!("{:?}", OriginalView::Omitted), "Omitted");
    }
}
