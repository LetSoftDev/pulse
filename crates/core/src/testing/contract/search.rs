//! [`SearchIndex`] contract (FR-05). Each case gets the store the index
//! reads from and the index itself; data goes in through the store.
//!
//! Only behaviour every adapter shares is pinned here. FTS5 specifics
//! (bidi separators, query bounds, snippet length) are tested in
//! `pulse-search`.

use crate::model::{Account, IncomingMessage};
use crate::ports::{SearchIndex, SearchQuery, Store};
use crate::testing::fixtures::{OWNER, account, account_at, batch, incoming};

/// Stores `messages` (id, date, subject, body) for a fresh account.
async fn seed(store: &dyn Store, messages: &[(&str, i64, &str, &str)]) -> Account {
    let account = account();
    store.insert_account(&account).await.unwrap();
    store
        .ingest(&batch(&account, to_incoming(messages), None))
        .await
        .unwrap();
    account
}

fn to_incoming(messages: &[(&str, i64, &str, &str)]) -> Vec<IncomingMessage> {
    messages
        .iter()
        .map(|(id, date, subject, body)| {
            let mut message = incoming(id, "anna@pulse.example", &[OWNER], *date);
            message.subject = Some((*subject).to_owned());
            message.body_text = (*body).to_owned();
            message
        })
        .collect()
}

/// The dates of the hits, which the cases use to name their messages.
async fn dates(search: &dyn SearchIndex, query: SearchQuery) -> Vec<i64> {
    let hits = search.search(&query).await.unwrap();
    hits.iter().map(|hit| hit.date.as_millis()).collect()
}

/// Every word must match, as a prefix, in the subject or the body; case
/// does not matter.
pub async fn every_word_must_match_as_a_prefix(store: &dyn Store, search: &dyn SearchIndex) {
    seed(
        store,
        &[
            ("m1@pulse.example", 1, "Contract draft", "Please review"),
            ("m2@pulse.example", 2, "Lunch", "Contracts are boring"),
        ],
    )
    .await;
    assert_eq!(dates(search, SearchQuery::new("CONTR")).await, [2, 1]);
    assert_eq!(
        dates(search, SearchQuery::new("contract review")).await,
        [1]
    );
    assert!(dates(search, SearchQuery::new("ontract")).await.is_empty());
    assert!(
        dates(search, SearchQuery::new("contract dinner"))
            .await
            .is_empty()
    );
}

/// `ё`/`е` and Greek accents match both ways, and the snippet shows the
/// message's own spelling.
pub async fn yo_and_greek_accents_are_folded(store: &dyn Store, search: &dyn SearchIndex) {
    seed(
        store,
        &[
            ("m1@pulse.example", 1, "Отчёт", "Отчёт готов"),
            ("m2@pulse.example", 2, "Ώρα", "καλή ώρα"),
            ("m3@pulse.example", 3, "Елка", "елка во дворе"),
        ],
    )
    .await;
    let hits = search.search(&SearchQuery::new("отчет")).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("Отчёт"), "{:?}", hits[0].snippet);
    assert_eq!(dates(search, SearchQuery::new("ёлка")).await, [3]);
    assert_eq!(dates(search, SearchQuery::new("ωρα")).await, [2]);
    assert_eq!(dates(search, SearchQuery::new("ΚΑΛΉ")).await, [2]);
}

/// Latin diacritics are ignored both ways, whatever the case.
pub async fn latin_accents_are_ignored(store: &dyn Store, search: &dyn SearchIndex) {
    seed(
        store,
        &[
            ("m1@pulse.example", 1, "Café", "see you there"),
            ("m2@pulse.example", 2, "CV", "my résumé"),
            ("m3@pulse.example", 3, "Idea", "a naïve plan"),
            ("m4@pulse.example", 4, "Lunch", "plain cafe"),
        ],
    )
    .await;
    assert_eq!(dates(search, SearchQuery::new("cafe")).await, [4, 1]);
    assert_eq!(dates(search, SearchQuery::new("CAFÉ")).await, [4, 1]);
    assert_eq!(dates(search, SearchQuery::new("resume")).await, [2]);
    assert_eq!(dates(search, SearchQuery::new("naive")).await, [3]);
}

/// A query can be limited to one account; every hit names its account.
pub async fn account_filter_limits_the_hits(store: &dyn Store, search: &dyn SearchIndex) {
    let first = seed(store, &[("m1@pulse.example", 1, "Budget", "numbers")]).await;
    let second = account_at("second@pulse.example");
    store.insert_account(&second).await.unwrap();
    let mut other = incoming(
        "m2@pulse.example",
        "anna@pulse.example",
        &["second@pulse.example"],
        2,
    );
    other.subject = Some("Budget".into());
    store
        .ingest(&batch(&second, vec![other], None))
        .await
        .unwrap();

    let all = search.search(&SearchQuery::new("budget")).await.unwrap();
    let accounts: Vec<_> = all.iter().map(|hit| hit.account_id).collect();
    assert_eq!(accounts, [second.id, first.id]);
    let only_first = search
        .search(&SearchQuery::new("budget").in_account(first.id))
        .await
        .unwrap();
    assert_eq!(only_first.len(), 1);
    assert_eq!(only_first[0].account_id, first.id);
}

/// Hits come newest first, at most `limit` of them; each names its message
/// and conversation.
pub async fn newest_first_up_to_the_limit(store: &dyn Store, search: &dyn SearchIndex) {
    seed(
        store,
        &[
            ("m1@pulse.example", 10, "Plan", "alpha"),
            ("m3@pulse.example", 30, "Plan", "alpha"),
            ("m2@pulse.example", 20, "Plan", "alpha"),
        ],
    )
    .await;
    assert_eq!(
        dates(search, SearchQuery::new("alpha").with_limit(2)).await,
        [30, 20]
    );
    let hit = &search.search(&SearchQuery::new("alpha")).await.unwrap()[0];
    let message = store.message(hit.message_id).await.unwrap();
    assert_eq!(message.message_id_header, "m3@pulse.example");
    assert_eq!(hit.conversation_id, message.conversation_id);
    assert!(
        search
            .search(&SearchQuery::new("alpha").with_limit(0))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Punctuation alone is not a query.
pub async fn a_query_without_words_finds_nothing(store: &dyn Store, search: &dyn SearchIndex) {
    seed(store, &[("m1@pulse.example", 1, "Plan", "alpha")]).await;
    for text in ["", "  ", ",.!", "\"*\""] {
        assert!(
            search
                .search(&SearchQuery::new(text))
                .await
                .unwrap()
                .is_empty(),
            "{text:?}"
        );
    }
}

/// Mail of a deleted account is no longer found.
pub async fn deleted_accounts_are_not_found(store: &dyn Store, search: &dyn SearchIndex) {
    let account = seed(store, &[("m1@pulse.example", 1, "Квартал", "отчёт")]).await;
    assert_eq!(dates(search, SearchQuery::new("квартал")).await, [1]);
    crate::testing::delete_whole(store, account.id, 2)
        .await
        .unwrap();
    assert!(dates(search, SearchQuery::new("квартал")).await.is_empty());
}

/// Mail of an account being deleted is no longer found, from the start of
/// the deletion.
pub async fn an_account_being_deleted_is_not_searched(store: &dyn Store, search: &dyn SearchIndex) {
    let account = seed(store, &[("m1@pulse.example", 1, "Квартал", "отчёт")]).await;
    store.begin_account_deletion(account.id).await.unwrap();
    assert!(dates(search, SearchQuery::new("квартал")).await.is_empty());
}

/// A query can be limited to one conversation. The limit counts only that
/// conversation's hits: newer hits elsewhere, more than `limit` of them, do
/// not crowd it out.
pub async fn search_can_be_limited_to_a_conversation(store: &dyn Store, search: &dyn SearchIndex) {
    let account = seed(store, &[("m1@pulse.example", 1, "Budget", "numbers")]).await;
    let others: Vec<IncomingMessage> = (2..=4)
        .map(|date| {
            let id = format!("b{date}@pulse.example");
            let mut message = incoming(&id, "boris@pulse.example", &[OWNER], date);
            message.subject = Some("Budget".into());
            message
        })
        .collect();
    store.ingest(&batch(&account, others, None)).await.unwrap();
    let all = search.search(&SearchQuery::new("budget")).await.unwrap();
    let anna = all.last().unwrap().conversation_id;
    assert!(all[..3].iter().all(|hit| hit.conversation_id != anna));

    let query = SearchQuery::new("budget")
        .in_conversation(anna)
        .with_limit(2);
    let hits = search.search(&query).await.unwrap();
    let dates: Vec<_> = hits.iter().map(|hit| hit.date.as_millis()).collect();
    assert_eq!(dates, [1]);
    assert_eq!(hits[0].conversation_id, anna);
}

/// One hit a conversation, its newest. A conversation full of hits hides no
/// other, and the limit counts conversations.
pub async fn search_can_give_the_newest_hit_of_every_chat(
    store: &dyn Store,
    search: &dyn SearchIndex,
) {
    let account = seed(
        store,
        &[
            ("a1@pulse.example", 1, "Budget", "numbers"),
            ("a2@pulse.example", 2, "Budget", "more numbers"),
        ],
    )
    .await;
    let boris: Vec<IncomingMessage> = (3..=8)
        .map(|date| {
            let id = format!("b{date}@pulse.example");
            let mut message = incoming(&id, "boris@pulse.example", &[OWNER], date);
            message.subject = Some("Budget".into());
            message
        })
        .collect();
    store.ingest(&batch(&account, boris, None)).await.unwrap();
    let query = SearchQuery::new("budget").newest_per_chat();
    assert_eq!(dates(search, query.clone().with_limit(2)).await, [8, 2]);
    assert_eq!(dates(search, query.with_limit(1)).await, [8]);
}
