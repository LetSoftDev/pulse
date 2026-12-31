//! Letters that search treats as equal although SQLite's tokenizer does not
//! (ADR 0005). The store indexes folded text and the search adapters fold
//! the query with the same table, so `отчет` finds `Отчёт`.

use icu_normalizer::DecomposingNormalizerBorrowed;

/// Pairs `(letter, replacement)` applied by [`fold_for_search`].
///
/// SQLite's `unicode61 remove_diacritics 2` already ignores case and Latin
/// accents; this table covers the scripts it leaves alone:
///
/// - Russian `ё` is written as `е` in most texts, so people search for it
///   that way.
/// - Greek vowels with tonos or dialytika are searched without the accent.
///
/// Every replacement has the same UTF-8 length as its letter, so folded
/// text has the same byte offsets as the original; `pulse-search` relies on
/// that to show snippets in the user's own spelling.
///
/// Changing this table changes what the index contains: add a storage
/// migration that rebuilds the index (`INSERT INTO messages_fts
/// (messages_fts) VALUES ('rebuild')`) in the same change, then update the
/// pinned copy in `pulse-storage`'s schema tests.
pub const SEARCH_FOLDS: &[(char, char)] = &[
    ('ё', 'е'),
    ('Ё', 'Е'),
    ('ά', 'α'),
    ('έ', 'ε'),
    ('ή', 'η'),
    ('ί', 'ι'),
    ('ό', 'ο'),
    ('ύ', 'υ'),
    ('ώ', 'ω'),
    ('ϊ', 'ι'),
    ('ϋ', 'υ'),
    ('ΐ', 'ι'),
    ('ΰ', 'υ'),
    ('Ά', 'Α'),
    ('Έ', 'Ε'),
    ('Ή', 'Η'),
    ('Ί', 'Ι'),
    ('Ό', 'Ο'),
    ('Ύ', 'Υ'),
    ('Ώ', 'Ω'),
    ('Ϊ', 'Ι'),
    ('Ϋ', 'Υ'),
];

/// The smallest and largest letter in [`SEARCH_FOLDS`]. Every character
/// outside this range (all of ASCII and Latin) folds to itself, so it skips
/// the table lookup: the index folds every stored subject and body.
const FOLDED_RANGE: std::ops::RangeInclusive<char> = 'Ά'..='ё';

/// `text` with every letter of [`SEARCH_FOLDS`] replaced. The result has
/// the same length in bytes, and the same byte offset for every character.
#[must_use]
pub fn fold_for_search(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    text.chars().map(fold_search_char).collect()
}

/// One character folded like [`fold_for_search`] does it, for callers that
/// compare text without building a folded copy.
#[must_use]
pub fn fold_search_char(c: char) -> char {
    if !FOLDED_RANGE.contains(&c) {
        return c;
    }
    SEARCH_FOLDS
        .iter()
        .find(|(letter, _)| *letter == c)
        .map_or(c, |(_, replacement)| *replacement)
}

/// Lowercase letters without their accents, to compare names in memory. Macs
/// write `й` in a file name as two characters, a keyboard types one: taken
/// apart, both read the same.
pub(crate) fn fold_accents(text: &str) -> String {
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(text)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_yo_in_both_cases() {
        assert_eq!(fold_for_search("Отчёт, ЁЛКА"), "Отчет, ЕЛКА");
    }

    #[test]
    fn folds_greek_accents() {
        assert_eq!(fold_for_search("Ώρα άλφα ΐ"), "Ωρα αλφα ι");
    }

    #[test]
    fn leaves_other_text_alone() {
        let text = "café Йога їжак ß 東京 😀";
        assert_eq!(fold_for_search(text), text);
    }

    /// Snippet restoration in `pulse-search` maps folded byte offsets back
    /// to the original text, which only works if folding keeps lengths.
    #[test]
    fn every_fold_keeps_the_utf8_length() {
        for (letter, replacement) in SEARCH_FOLDS {
            assert_eq!(
                letter.len_utf8(),
                replacement.len_utf8(),
                "{letter} -> {replacement}"
            );
        }
    }

    /// The fast path in `fold_search_char` skips every character outside
    /// `FOLDED_RANGE`, so a letter added outside it would never fold.
    #[test]
    fn every_folded_letter_is_inside_the_fast_path_range() {
        for (letter, _) in SEARCH_FOLDS {
            assert!(FOLDED_RANGE.contains(letter), "{letter}");
        }
        assert_eq!(fold_search_char('a'), 'a');
        assert_eq!(fold_search_char('ё'), 'е');
    }

    #[test]
    fn the_table_has_no_duplicate_letters() {
        for (index, (letter, _)) in SEARCH_FOLDS.iter().enumerate() {
            assert!(
                !SEARCH_FOLDS[index + 1..]
                    .iter()
                    .any(|(other, _)| other == letter),
                "{letter} is listed twice"
            );
        }
    }
}
