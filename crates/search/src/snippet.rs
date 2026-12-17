//! Showing snippets in the user's own spelling.
//!
//! FTS5 builds snippets from the folded text it indexes, so a snippet of
//! `Отчёт готов` reads `Отчет готов`. Folding keeps every character's UTF-8
//! length (`pulse_core::rules::SEARCH_FOLDS`), so the snippet's text sits at
//! the same byte offsets in the original column: find it in the folded
//! original and cut the same range out of the original.

use pulse_core::rules::fold_search_char;

// [plan:impl]
/// What FTS5 puts around a snippet that does not start or end with its
/// column (the `…` passed to `snippet()` in `SEARCH_SQL`).
pub(crate) const ELLIPSIS: &str = "…";

/// `folded` (a snippet of folded text) in the spelling of the first of
/// `originals` that contains it. Falls back to `folded` when none does,
/// which cannot happen for snippets FTS5 built from these columns.
pub(crate) fn restore_snippet(folded: &str, originals: &[Option<&str>]) -> String {
    let core = folded.trim_start_matches(ELLIPSIS);
    let prefix = &folded[..folded.len() - core.len()];
    let core = core.trim_end_matches(ELLIPSIS);
    let suffix = &folded[prefix.len() + core.len()..];
    for original in originals.iter().flatten() {
        if let Some(start) = find_folded(original, core) {
            let text = &original[start..start + core.len()];
            return format!("{prefix}{text}{suffix}");
        }
    }
    folded.to_owned()
}

/// The byte offset in `original` of text that folds to `folded`. Compares
/// character by character instead of folding a copy of `original`: a hit's
/// body can be large, and a search shows up to 50 hits.
fn find_folded(original: &str, folded: &str) -> Option<usize> {
    let first = folded.chars().next()?;
    original
        .char_indices()
        .filter(|(_, c)| fold_search_char(*c) == first)
        .map(|(start, _)| start)
        .find(|&start| {
            // Folding keeps byte lengths, so the match has `folded`'s length.
            original
                .get(start..start + folded.len())
                .is_some_and(|candidate| candidate.chars().map(fold_search_char).eq(folded.chars()))
        })
}
// [/plan:impl]

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_the_original_letters() {
        assert_eq!(
            restore_snippet("Отчет готов", &[None, Some("Отчёт готов")]),
            "Отчёт готов"
        );
    }

    #[test]
    fn keeps_the_ellipses_around_a_cut_snippet() {
        let original = "Начало. Ёлка стоит во дворе. Конец.";
        assert_eq!(
            restore_snippet("…Елка стоит во…", &[Some(original)]),
            "…Ёлка стоит во…"
        );
    }

    #[test]
    fn uses_the_column_the_snippet_came_from() {
        assert_eq!(
            restore_snippet("body Ωρα", &[Some("subject"), Some("body Ώρα")]),
            "body Ώρα"
        );
        assert_eq!(
            restore_snippet("Ωρα", &[Some("Ώρα subject"), Some("body")]),
            "Ώρα"
        );
    }

    #[test]
    fn skips_candidates_that_only_start_alike() {
        assert_eq!(restore_snippet("Елка", &[Some("Ель и Ёлка")]), "Ёлка");
    }

    #[test]
    fn unknown_text_comes_back_unchanged() {
        assert_eq!(
            restore_snippet("…elsewhere…", &[Some("body")]),
            "…elsewhere…"
        );
        assert_eq!(restore_snippet("", &[]), "");
    }
}
