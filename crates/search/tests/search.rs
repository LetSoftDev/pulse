//! Search over a real store (in memory, or on an encrypted file).

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use std::time::Instant;

use pulse_core::model::Category;
use pulse_core::ports::{AccountRepo, ConversationRepo, MessageRepo, SearchIndex, SearchQuery};
use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
use pulse_core::views::ChatListQuery;
use pulse_search::{FtsSearch, MAX_RESULTS};
use pulse_storage::{MasterKey, SqliteStore, lock_data_dir, open_data_dir};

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

/// Spec §11: search over 10 000 realistic messages (about 300 words each)
/// answers in under 500 ms, including a single-letter type-ahead query that
/// matches every message.
/// Run with `cargo test -p pulse-search --release -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "performance check; run in release mode"]
async fn search_over_ten_thousand_messages_is_fast() {
    let store = SqliteStore::open_in_memory().unwrap();
    seed(&store).await;
    searches_are_fast(&FtsSearch::new(store.database().clone())).await;
}

/// The same on the encrypted file the app uses (SQLCipher decrypts every
/// page read), searched through the reader connection; and a conversation
/// page, the other query the UI waits on, answers in under 300 ms.
#[tokio::test]
#[ignore = "performance check; run in release mode"]
async fn search_and_paging_over_an_encrypted_file_are_fast() {
    let dir = tempfile::tempdir().unwrap();
    let data = open_data_dir(
        lock_data_dir(&dir.path().join("data")).unwrap(),
        &MasterKey::generate().unwrap(),
    )
    .unwrap();
    seed(&data.store).await;
    searches_are_fast(&FtsSearch::new(data.store.database().clone())).await;

    let mut conversations = Vec::new();
    for category in [Category::Chat, Category::OtherMail, Category::Newsletter] {
        conversations.extend(
            data.store
                .chat_list(&ChatListQuery::new(category))
                .await
                .unwrap(),
        );
    }
    let conversation = conversations.first().expect("seeded").conversation_id;
    let started = Instant::now();
    let page = data
        .store
        .messages_page(conversation, None, 50)
        .await
        .unwrap();
    let elapsed = started.elapsed();
    eprintln!("page: {} messages in {elapsed:?}", page.len());
    assert!(!page.is_empty());
    assert!(elapsed.as_millis() < 300, "page took {elapsed:?}");
}

/// 10 000 messages of about 300 words from 300 people.
async fn seed(store: &SqliteStore) {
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
}

async fn searches_are_fast(search: &FtsSearch) {
    for query in ["проект сроки", "a"] {
        let started = Instant::now();
        let hits = search
            .search(&SearchQuery::new(query).with_limit(50))
            .await
            .unwrap();
        let elapsed = started.elapsed();
        eprintln!("query {query:?}: {} hits in {elapsed:?}", hits.len());
        assert_eq!(hits.len(), 50);
        assert!(elapsed.as_millis() < 500, "{query:?} took {elapsed:?}");
    }
}
