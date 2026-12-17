//! Helpers shared by the integration tests of this crate.

// Each test file compiles this module separately and uses only part of it.
#![allow(dead_code)]

use pulse_core::model::{Account, IncomingMessage};
use pulse_core::ports::{AccountRepo, MessageRepo, SearchHit, SearchIndex, SearchQuery};
use pulse_core::testing::fixtures::{OWNER, account, batch, incoming};
use pulse_search::FtsSearch;
use pulse_storage::SqliteStore;

/// A store holding `messages` in one account, and search over it.
pub async fn setup(messages: Vec<IncomingMessage>) -> (SqliteStore, FtsSearch, Account) {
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

/// A message from Anna to the owner.
pub fn message(id: &str, date: i64, subject: &str, body: &str) -> IncomingMessage {
    let mut message = incoming(id, "anna@pulse.example", &[OWNER], date);
    message.subject = Some(subject.into());
    message.body_text = body.into();
    message
}

/// Up to 10 hits for `text`.
pub async fn find(search: &FtsSearch, text: &str) -> Vec<SearchHit> {
    search
        .search(&SearchQuery::new(text).with_limit(10))
        .await
        .unwrap()
}
