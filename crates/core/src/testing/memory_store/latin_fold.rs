//! Latin accent folding for the in-memory [`SearchIndex`](crate::ports::SearchIndex),
//! so the fake ignores accents the way SQLite's `unicode61
//! remove_diacritics 2` tokenizer does (`cafe` finds `café`).
//!
//! It covers the lowercase letters of Latin-1 Supplement and Latin
//! Extended-A that are a base letter plus an accent, which is what the
//! search contract tests. Like FTS5, it leaves letters without such a
//! decomposition (`æ`, `ø`, `ð`, `þ`, `ß`, `đ`, `ħ`, `ł`, `œ`, …) as they
//! are. Production code never uses this: SQLite folds the real index.

/// `letter` without its accent; other characters are returned unchanged.
/// Expects lowercase input: callers lowercase first.
pub(super) fn strip_latin_accent(letter: char) -> char {
    match letter {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' => 's',
        'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::strip_latin_accent;

    #[test]
    fn accents_go_and_other_letters_stay() {
        let folded: String = "résumé naïve çà ŝ øæß ё"
            .chars()
            .map(strip_latin_accent)
            .collect();
        assert_eq!(folded, "resume naive ca s øæß ё");
    }
}
