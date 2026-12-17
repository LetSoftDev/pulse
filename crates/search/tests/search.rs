//! Search over a real (in-memory) store.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::time::Instant;

use pulse_core::model::{Account, IncomingMessage};
use pulse_core::ports::{AccountRepo, MessageRepo, SearchIndex};
use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
use pulse_search::{FtsSearch, MAX_RESULTS};
use pulse_storage::SqliteStore;

async fn setup(messages: Vec<IncomingMessage>) -> (SqliteStore, FtsSearch, Account) {
    let store = SqliteStore::open_in_memory().unwrap();
    let account = account();
    store.insert_account(&account).await.unwrap();
    store
        .ingest(&batch(&account, messages, None))
        .await
        .unwrap();
    let search = FtsSearch::new(store.database().clone());
    (store, search, account)
}

fn message(id: &str, date: i64, subject: &str, body: &str) -> IncomingMessage {
    let mut message = incoming(id, "anna@pulse.example", &[OWNER], date);
    message.subject = Some(subject.into());
    message.body_text = body.into();
    message
}

#[tokio::test]
async fn finds_by_prefix_case_and_diacritics_newest_first() {
    let (_store, search, _) = setup(vec![
        message(
            "m1@pulse.example",
            1_000,
            "Квартира",
            "Привет! Договор во вложении.",
        ),
        message("m2@pulse.example", 2_000, "Café", "Встречаемся в кафе"),
        message("m3@pulse.example", 3_000, "Отчёт", "привет ещё раз"),
    ])
    .await;

    let hits = search.search("прив", 10).await.unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits[0].date > hits[1].date, "newest first");
    assert!(hits[0].snippet.to_lowercase().contains("привет"));

    assert_eq!(
        search.search("cafe", 10).await.unwrap().len(),
        1,
        "diacritics ignored, subject indexed"
    );
    assert_eq!(
        search.search("привет договор", 10).await.unwrap().len(),
        1,
        "all words must match"
    );
    assert_eq!(search.search("привет", 1).await.unwrap().len(), 1, "limit");
    assert!(search.search("   ", 10).await.unwrap().is_empty());
    assert!(search.search("отсутствует", 10).await.unwrap().is_empty());
}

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
    assert_eq!(search.search("анна", 10).await.unwrap().len(), 2);
    assert_eq!(search.search("АННА", 10).await.unwrap().len(), 2);
    assert_eq!(search.search("Анна", 10).await.unwrap().len(), 2);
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
    assert!(search.search("cafe", 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn words_beyond_the_cap_are_ignored_but_the_message_still_matches() {
    let words: Vec<String> = (0..40).map(|i| format!("word{i}")).collect();
    let (_store, search, _) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "S",
        &words.join(" "),
    )])
    .await;
    let hits = search.search(&words.join(" "), 10).await.unwrap();
    assert_eq!(hits.len(), 1, "a superset of the exact result");
}

#[tokio::test]
async fn hostile_queries_are_searched_for_literally_and_never_fail() {
    let (_store, search, _) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "Report",
        "alpha beta gamma NEAR secret",
    )])
    .await;

    let hostile = [
        "\"",
        "\"\"",
        "alpha\"",
        "\"alpha",
        "*",
        "alpha*",
        "^alpha",
        "subject:alpha",
        "body_text:alpha",
        "{subject body_text}: alpha",
        "NEAR(alpha beta)",
        "NEAR(alpha beta, 2)",
        "alpha AND beta",
        "alpha OR zzz",
        "alpha NOT beta",
        "(alpha",
        "alpha)",
        "((((((alpha))))))",
        "-alpha",
        "alpha -beta",
        "+alpha",
        "alpha; DROP TABLE messages; --",
        "' OR 1=1 --",
        "alpha\0beta",
        "\u{1}\u{2}\u{1f}alpha",
        "😀 alpha 😀",
        "\u{202e}alpha",
    ];
    for query in hostile {
        let result = search.search(query, 10).await;
        assert!(result.is_ok(), "query {query:?} failed: {result:?}");
    }

    // Operators are plain words, not syntax: `OR zzz` does not widen the
    // match, `NOT beta` does not exclude it, column filters do not apply.
    assert!(search.search("alpha OR zzz", 10).await.unwrap().is_empty());
    assert_eq!(search.search("alpha NOT beta", 10).await.unwrap().len(), 0);
    assert_eq!(search.search("alpha beta", 10).await.unwrap().len(), 1);
    assert_eq!(search.search("subject:Report", 10).await.unwrap().len(), 0);
    assert_eq!(search.search("near secret", 10).await.unwrap().len(), 1);
    assert_eq!(search.search("alpha\0beta", 10).await.unwrap().len(), 1);

    // The store is intact after all of the above.
    assert_eq!(search.search("gamma", 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn very_long_queries_do_not_fail() {
    let (_store, search, _) = setup(vec![message("m1@pulse.example", 1_000, "S", "alpha")]).await;
    let many_words = "alpha ".repeat(50_000);
    assert_eq!(search.search(&many_words, 10).await.unwrap().len(), 1);
    let one_word = "a".repeat(1_000_000);
    assert!(search.search(&one_word, 10).await.unwrap().is_empty());
    let nested = format!("{}alpha{}", "(".repeat(10_000), ")".repeat(10_000));
    assert_eq!(search.search(&nested, 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn limit_zero_returns_nothing() {
    let (_store, search, _) = setup(vec![message("m1@pulse.example", 1_000, "S", "alpha")]).await;
    assert!(search.search("alpha", 0).await.unwrap().is_empty());
}

#[tokio::test]
async fn the_limit_is_capped_at_max_results() {
    let total = i64::from(MAX_RESULTS) + 1;
    let messages = (0..total)
        .map(|n| message(&format!("m{n}@pulse.example"), 1_000 + n, "S", "alpha"))
        .collect();
    let (_store, search, _) = setup(messages).await;
    let hits = search.search("alpha", u32::MAX).await.unwrap();
    assert_eq!(hits.len(), MAX_RESULTS as usize);
}

#[tokio::test]
async fn snippets_come_only_from_the_matched_message() {
    let (_store, search, _) = setup(vec![
        message("m1@pulse.example", 1_000, "Plan", "public launch notes"),
        message(
            "m2@pulse.example",
            2_000,
            "Other",
            "confidential budget figures",
        ),
    ])
    .await;
    let hits = search.search("launch", 10).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("launch"));
    assert!(!hits[0].snippet.contains("confidential"));
    assert!(!hits[0].snippet.contains("budget"));
}

#[tokio::test]
async fn deleted_accounts_disappear_from_the_index() {
    let (store, search, account) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "Отчёт",
        "квартальный отчёт",
    )])
    .await;
    assert_eq!(search.search("квартальный", 10).await.unwrap().len(), 1);
    store.delete_account(account.id).await.unwrap();
    assert!(search.search("квартальный", 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_subject_only_match_gets_a_snippet_from_the_subject() {
    let (_store, search, _) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "Договор аренды",
        "Текст письма без искомого слова",
    )])
    .await;
    let hits = search.search("аренды", 10).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0].snippet.contains("аренды"),
        "snippet: {:?}",
        hits[0].snippet
    );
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
    assert_eq!(search.search("anna", 10).await.unwrap().len(), 1);
    assert_eq!(search.search("שלום", 10).await.unwrap().len(), 1);
    assert_eq!(search.search("commented", 10).await.unwrap().len(), 1);
}

/// KNOWN LIMITATION (revisit in M2): `remove_diacritics 2` folds Latin
/// letters only, so other scripts match as written. Folding in the triggers
/// would make the index disagree with its content table and break FTS5
/// `rebuild`/`integrity-check`, so it needs a different design.
#[tokio::test]
async fn known_limitation_non_latin_diacritics_are_not_folded() {
    let (_store, search, _) = setup(vec![message(
        "m1@pulse.example",
        1_000,
        "Отчёт",
        "Отчёт готов",
    )])
    .await;
    assert_eq!(search.search("отчёт", 10).await.unwrap().len(), 1);
    assert!(search.search("отчет", 10).await.unwrap().is_empty());
}

/// Spec §11: search over 10 000 realistic messages (about 300 words each)
/// answers in under 500 ms, including a single-letter type-ahead query that
/// matches every message.
/// Run with `cargo test -p pulse-search --release -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "performance check; run in release mode"]
async fn search_over_ten_thousand_messages_is_fast() {
    const VOCABULARY: [&str; 16] = [
        "alpha",
        "project",
        "deadline",
        "аналитика",
        "проект",
        "сроки",
        "delivery",
        "budget",
        "meeting",
        "агент",
        "report",
        "review",
        "answer",
        "поставки",
        "contract",
        "plan",
    ];
    let store = SqliteStore::open_in_memory().unwrap();
    let account = account();
    store.insert_account(&account).await.unwrap();
    for chunk in 0..20 {
        let messages = (0..500)
            .map(|i| {
                let n = chunk * 500 + i;
                let peer = format!("person{}@pulse.example", n % 300);
                let mut m = incoming(
                    &format!("perf{n}@pulse.example"),
                    &peer,
                    &[OWNER],
                    i64::from(n),
                );
                m.body_text = (0..300)
                    .map(|w| VOCABULARY[(n + w * 7) as usize % VOCABULARY.len()])
                    .collect::<Vec<_>>()
                    .join(" ");
                m
            })
            .collect();
        store
            .ingest(&batch(&account, messages, None))
            .await
            .unwrap();
    }
    let search = FtsSearch::new(store.database().clone());

    for query in ["проект сроки", "a"] {
        let started = Instant::now();
        let hits = search.search(query, 50).await.unwrap();
        let elapsed = started.elapsed();
        eprintln!("query {query:?}: {} hits in {elapsed:?}", hits.len());
        assert_eq!(hits.len(), 50);
        assert!(elapsed.as_millis() < 500, "{query:?} took {elapsed:?}");
    }
}
