//! Search over a real in-memory store. How fast it is on 10 000 messages
//! is timed through the facade: `crates/runtime/tests/performance.rs`.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::ports::{SearchIndex, SearchQuery};
use pulse_search::MAX_RESULTS;

mod common;

use common::{find, message, setup};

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

    let hits = find(&search, "прив").await;
    assert_eq!(hits.len(), 2);
    assert!(hits[0].date > hits[1].date, "newest first");
    assert!(hits[0].snippet.to_lowercase().contains("привет"));

    assert_eq!(
        find(&search, "cafe").await.len(),
        1,
        "diacritics ignored, subject indexed"
    );
    assert_eq!(
        find(&search, "привет договор").await.len(),
        1,
        "all words must match"
    );
    assert_eq!(
        search
            .search(&SearchQuery::new("привет").with_limit(1))
            .await
            .unwrap()
            .len(),
        1,
        "limit"
    );
    assert!(find(&search, "   ").await.is_empty());
    assert!(find(&search, "отсутствует").await.is_empty());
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
    let hits = find(&search, &words.join(" ")).await;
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
        let result = search.search(&SearchQuery::new(query).with_limit(10)).await;
        assert!(result.is_ok(), "query {query:?} failed: {result:?}");
    }

    // Operators are plain words, not syntax: `OR zzz` does not widen the
    // match, `NOT beta` does not exclude it, column filters do not apply.
    assert!(find(&search, "alpha OR zzz").await.is_empty());
    assert_eq!(find(&search, "alpha NOT beta").await.len(), 0);
    assert_eq!(find(&search, "alpha beta").await.len(), 1);
    assert_eq!(find(&search, "subject:Report").await.len(), 0);
    assert_eq!(find(&search, "near secret").await.len(), 1);
    assert_eq!(find(&search, "alpha\0beta").await.len(), 1);

    // The store is intact after all of the above.
    assert_eq!(find(&search, "gamma").await.len(), 1);
}

#[tokio::test]
async fn very_long_queries_do_not_fail() {
    let (_store, search, _) = setup(vec![message("m1@pulse.example", 1_000, "S", "alpha")]).await;
    let many_words = "alpha ".repeat(50_000);
    assert_eq!(find(&search, &many_words).await.len(), 1);
    let one_word = "a".repeat(1_000_000);
    assert!(find(&search, &one_word).await.is_empty());
    let nested = format!("{}alpha{}", "(".repeat(10_000), ")".repeat(10_000));
    assert_eq!(find(&search, &nested).await.len(), 1);
}

#[tokio::test]
async fn limit_zero_returns_nothing() {
    let (_store, search, _) = setup(vec![message("m1@pulse.example", 1_000, "S", "alpha")]).await;
    assert!(
        search
            .search(&SearchQuery::new("alpha").with_limit(0))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn the_limit_is_capped_at_max_results() {
    let total = i64::from(MAX_RESULTS) + 1;
    let messages = (0..total)
        .map(|n| message(&format!("m{n}@pulse.example"), 1_000 + n, "S", "alpha"))
        .collect();
    let (_store, search, _) = setup(messages).await;
    let hits = search
        .search(&SearchQuery::new("alpha").with_limit(u32::MAX))
        .await
        .unwrap();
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
    let hits = find(&search, "launch").await;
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
    assert_eq!(find(&search, "квартальный").await.len(), 1);
    pulse_core::testing::delete_whole(&store, account.id, 500)
        .await
        .unwrap();
    assert!(find(&search, "квартальный").await.is_empty());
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
    let hits = find(&search, "аренды").await;
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0].snippet.contains("аренды"),
        "snippet: {:?}",
        hits[0].snippet
    );
}
