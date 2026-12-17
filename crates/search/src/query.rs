//! Turning what the user typed into an FTS5 `MATCH` expression.

use pulse_core::rules::fold_for_search;

/// Most words one query may use. Bounds the work a single query can cause;
/// nobody types more.
pub const MAX_TERMS: usize = 32;

/// Longest word, in characters, that is searched for. Longer words are cut.
pub const MAX_WORD_CHARS: usize = 64;

/// Builds an FTS5 query from free text: every word becomes a quoted prefix
/// term, and all terms must match. Anything that is not a letter or digit
/// separates words, so FTS5 operators typed by the user (`OR`, `NEAR`, `*`,
/// `"`, `-`, `:`, `^`, parentheses) are searched for literally instead of
/// being interpreted. Words contain only alphanumerics, so they can never
/// contain the `"` that would end a quoted term.
///
/// Words are folded like the index (`fold_for_search`, ADR 0005), so
/// `отчёт` and `отчет` are the same query.
///
/// Queries are bounded: only the first [`MAX_TERMS`] words count, each cut
/// to [`MAX_WORD_CHARS`] characters, to bound the work a single query can
/// cause.
///
/// Returns `None` when there is nothing to search for.
#[must_use]
pub fn to_match_expression(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(MAX_TERMS)
        .map(|word| {
            let word: String = word.chars().take(MAX_WORD_CHARS).collect();
            format!("\"{}\"*", fold_for_search(&word))
        })
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_become_quoted_prefix_terms() {
        assert_eq!(
            to_match_expression("Привет, мир!").as_deref(),
            Some("\"Привет\"* \"мир\"*")
        );
        assert_eq!(
            to_match_expression("anna@pulse.example").as_deref(),
            Some("\"anna\"* \"pulse\"* \"example\"*")
        );
    }

    #[test]
    fn fts_syntax_is_neutralized() {
        assert_eq!(
            to_match_expression("a OR b*").as_deref(),
            Some("\"a\"* \"OR\"* \"b\"*")
        );
        assert_eq!(
            to_match_expression("\"NEAR(x y)\" -z").as_deref(),
            Some("\"NEAR\"* \"x\"* \"y\"* \"z\"*")
        );
        assert_eq!(
            to_match_expression("subject:^x AND (y) NOT z\0\u{7}\n").as_deref(),
            Some("\"subject\"* \"x\"* \"AND\"* \"y\"* \"NOT\"* \"z\"*")
        );
    }

    #[test]
    fn only_alphanumerics_and_quotes_appear_in_the_output() {
        let hostile = "\"\" ' \\ ; -- /* */ ) ( { } [ ] ^ : * + ~ \u{0}\u{1f}\u{202e}😀 x\"y";
        let expression = to_match_expression(hostile).expect("x and y are words");
        assert_eq!(expression, "\"x\"* \"y\"*");
    }

    // [plan:query-test]
    #[test]
    fn words_are_folded_like_the_index() {
        assert_eq!(
            to_match_expression("Отчёт ώρα").as_deref(),
            Some("\"Отчет\"* \"ωρα\"*")
        );
    }
    // [/plan:query-test]

    #[test]
    fn nothing_to_search_for() {
        assert_eq!(to_match_expression("  ,.!  "), None);
        assert_eq!(to_match_expression(""), None);
        assert_eq!(to_match_expression("😀 \0 \u{7}"), None);
    }

    #[test]
    fn input_size_is_bounded() {
        let many = "a ".repeat(10_000);
        let expression = to_match_expression(&many).unwrap();
        assert_eq!(expression.matches('*').count(), MAX_TERMS);

        let long = "я".repeat(100_000);
        let expression = to_match_expression(&long).unwrap();
        assert_eq!(
            expression.chars().filter(|c| *c == 'я').count(),
            MAX_WORD_CHARS
        );
    }
}
