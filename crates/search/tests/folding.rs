//! What search treats as the same word: case, script, accents, `ё` and
//! bidi controls. Runs against a real (in-memory) store.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

mod common;

use common::{find, message, setup};

#[tokio::test]
async fn cyrillic_names_ignore_case() {
    let (_store, search, _) = setup(vec![
        message(
            "m1@pulse.example",
            1_000,
            "Встреча",
            "Анна принесёт документы",
        ),
        message("m2@pulse.example", 2_000, "Re", "написала анна вчера"),
    ])
    .await;
    assert_eq!(find(&search, "анна").await.len(), 2);
    assert_eq!(find(&search, "АННА").await.len(), 2);
    assert_eq!(find(&search, "Анна").await.len(), 2);
}

#[tokio::test]
async fn latin_query_does_not_match_cyrillic_text() {
    let (_store, search, _) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "S",
        "Встречаемся в кафе",
    )])
    .await;
    assert!(find(&search, "cafe").await.is_empty());
}

/// Mail clients wrap names in Unicode bidi isolates (U+2066-U+2069); SQLite's
/// tokenizer would treat them as letters, so storage declares them separators.
#[tokio::test]
async fn bidi_isolates_around_words_do_not_hide_them() {
    let (_store, search, _) = setup(vec![
        message(
            "m1@pulse.example",
            1_000,
            "S",
            "\u{2068}Anna\u{2069} commented",
        ),
        message("m2@pulse.example", 2_000, "S", "\u{2067}שלום\u{2069} עולם"),
    ])
    .await;
    assert_eq!(find(&search, "anna").await.len(), 1);
    assert_eq!(find(&search, "שלום").await.len(), 1);
    assert_eq!(find(&search, "commented").await.len(), 1);
}

// [plan:flipped]
/// `ё` and `е`, and Greek letters with and without accents, match each
/// other in both directions (ADR 0005); the snippet keeps the message's own
/// spelling.
#[tokio::test]
async fn yo_and_greek_accents_are_folded() {
    let (_store, search, _) = setup(vec![
        message("m1@pulse.example", 1_000, "Отчёт", "Отчёт готов"),
        message("m2@pulse.example", 2_000, "Ώρα", "καλή ώρα"),
        message("m3@pulse.example", 3_000, "Елка", "елка во дворе"),
    ])
    .await;
    let hits = find(&search, "отчет").await;
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("Отчёт"), "{:?}", hits[0].snippet);
    assert_eq!(find(&search, "отчёт").await.len(), 1);
    assert_eq!(find(&search, "ёлка").await.len(), 1);
    assert_eq!(find(&search, "ωρα").await.len(), 1);
    assert_eq!(find(&search, "ΚΑΛΗ").await.len(), 1);
}
// [/plan:flipped]
