//! The size limit on HTML that is stored with a message, and the `data:`
//! URLs that do not count towards it (and are not stored).

use std::borrow::Cow;

/// HTML longer than this, once its `data:` URLs are removed, is not stored
/// with the message (`html_omitted`; the UI offers the original .eml
/// instead).
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

/// `html` without its `data:` URLs, if that is within [`MAX_HTML_BYTES`].
pub(crate) fn within_size(html: &str) -> Option<Cow<'_, str>> {
    let html = strip_data_urls(html);
    (html.len() <= MAX_HTML_BYTES).then_some(html)
}

/// `html` without its `data:` URLs in attribute values (inline images):
/// each such value is emptied. Displaying would remove them anyway,
/// and they are most of the size of many newsletters. Only values that
/// start with `data:` right after `=` (and an optional quote) are touched;
/// `data:` in text is a word. One pass, linear in the input.
fn strip_data_urls(html: &str) -> Cow<'_, str> {
    let bytes = html.as_bytes();
    let mut kept: Vec<(usize, usize)> = Vec::new();
    let (mut copied, mut start) = (0, 0);
    while let Some(offset) = find_ignoring_case(&bytes[start..], b"data:") {
        let at = start + offset;
        let before = bytes[..at].trim_ascii_end();
        let (quote, before_value) = match before.split_last() {
            Some((&quote @ (b'"' | b'\''), rest)) => (Some(quote), rest.trim_ascii_end()),
            _ => (None, before),
        };
        if !before_value.ends_with(b"=") {
            start = at + 1;
            continue;
        }
        let value = &bytes[at..];
        let length = match quote {
            Some(quote) => value.iter().position(|&b| b == quote),
            None => value
                .iter()
                .position(|&b| b.is_ascii_whitespace() || b == b'>'),
        }
        .unwrap_or(value.len());
        kept.push((copied, at));
        copied = at + length;
        start = copied;
    }
    if kept.is_empty() {
        return Cow::Borrowed(html);
    }
    kept.push((copied, html.len()));
    // Every cut is at an ASCII byte (`d` of `data:`, a quote, a space or
    // `>`), so every piece is valid UTF-8.
    Cow::Owned(kept.iter().map(|&(from, to)| &html[from..to]).collect())
}

fn find_ignoring_case(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_is_limited() {
        let text = "x".repeat(MAX_HTML_BYTES);
        assert!(within_size(&text).is_some());
        assert_eq!(within_size(&format!("{text}x")), None);
    }

    /// A newsletter whose images are `data:` URLs is measured without them.
    #[test]
    fn data_urls_do_not_count() {
        let html = format!("<img src=\"data:,{}\">", "A".repeat(MAX_HTML_BYTES));
        assert_eq!(within_size(&html).unwrap(), "<img src=\"\">");
    }

    #[test]
    fn data_urls_in_attributes_are_emptied() {
        let image = format!("<img src=\"data:image/png;base64,{}\">", "A".repeat(1_000));
        assert_eq!(strip_data_urls(&image), "<img src=\"\">");
        assert_eq!(strip_data_urls("<img src='DATA:x,1'>"), "<img src=''>");
        assert_eq!(
            strip_data_urls("<img src=data:x,1 alt=a><b>Ü</b>"),
            "<img src= alt=a><b>Ü</b>"
        );
    }

    /// In text, `data:` is just a word, and HTML without a `data:` URL is
    /// not copied.
    #[test]
    fn text_is_kept() {
        let text = "<p>the data: 1, 2, 3</p>";
        assert!(matches!(strip_data_urls(text), Cow::Borrowed(t) if t == text));
    }
}
