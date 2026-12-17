//! Search over a real (in-memory) store.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::time::Instant;

use pulse_core::model::{Account, IncomingMessage};
use pulse_core::ports::{AccountRepo, MessageRepo, SearchIndex};
use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
use pulse_search::FtsSearch;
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

/// Spec §11: search over 10 000 messages answers in under 500 ms.
/// Run with `cargo test -p pulse-search --release -- --ignored`.
#[tokio::test]
#[ignore = "performance check; run in release mode"]
async fn search_over_ten_thousand_messages_is_fast() {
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
                m.body_text = format!("Сообщение номер {n}: обсуждаем проект и сроки поставки");
                m
            })
            .collect();
        store
            .ingest(&batch(&account, messages, None))
            .await
            .unwrap();
    }
    let search = FtsSearch::new(store.database().clone());

    let started = Instant::now();
    let hits = search.search("проект сроки", 50).await.unwrap();
    let elapsed = started.elapsed();
    assert_eq!(hits.len(), 50);
    assert!(elapsed.as_millis() < 500, "search took {elapsed:?}");
}
