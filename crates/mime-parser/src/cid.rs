//! `cid:` URLs (RFC 2392): how a message's HTML refers to its own parts.

use std::collections::HashSet;

use percent_encoding::percent_decode_str;

/// The Content-ID a `cid:` URL names, as its part may have it: as written,
/// then with its percent escapes decoded (`logo%40pulse.example`), which
/// the RFC asks for and only some mail programs do.
pub(crate) fn spellings(id: &str) -> [String; 2] {
    let decoded = percent_decode_str(id).decode_utf8_lossy().into_owned();
    [id.to_owned(), decoded]
}

/// Every Content-ID that `html` refers to as `cid:<id>` (the scheme in any
/// case), in both [`spellings`]. Whole: `cid:logo2` refers to `logo2`, not
/// to `logo`. One pass over the text, which is not parsed: character
/// references (`cid:a&#64;b`) stay as written.
pub(crate) fn references(html: &str) -> HashSet<String> {
    let lowercase = html.to_ascii_lowercase();
    let mut found = HashSet::new();
    let mut at = 0;
    while let Some(offset) = lowercase[at..].find(SCHEME) {
        let start = at + offset + SCHEME.len();
        let end = html[start..]
            .find(ends_reference)
            .map_or(html.len(), |length| start + length);
        found.extend(spellings(&html[start..end]));
        // Past the whole id, so ids never overlap: their total size is at
        // most the text's.
        at = end;
    }
    found
}

const SCHEME: &str = "cid:";

/// Whether `c` cannot be part of an id: it ends the attribute value or the
/// CSS `url()`.
fn ends_reference(c: char) -> bool {
    matches!(c, '"' | '\'' | ')' | '>' | '<') || c.is_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_whole_and_decoded() {
        let html = "<img src=\"CID:logo2\"><td background=cid:a%40pulse.example>cid:x</td>";
        let mut found: Vec<_> = references(html).into_iter().collect();
        found.sort();
        assert_eq!(
            found,
            ["a%40pulse.example", "a@pulse.example", "logo2", "x"]
        );
    }
    /// Every incoming mail is scanned. An id that itself holds `cid:` is
    /// one reference, not one for each `cid:` in it: 2 MiB of them would
    /// otherwise keep a terabyte of overlapping ids.
    #[test]
    fn repeated_schemes_are_one_reference() {
        let html = "cid:".repeat(2_000);
        assert_eq!(references(&html).len(), 1);
    }
}
