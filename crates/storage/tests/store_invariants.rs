//! Storage behaviour the shared contract cannot express: atomicity of a
//! failing batch, the full-text index, and error messages.

// Test code: a panic *is* the failure report.
#![allow(clippy::unwrap_used)]

use pulse_core::CoreError;
use pulse_core::model::{AttachmentMeta, FolderCursor};
use pulse_core::ports::{AccountRepo, ContactRepo, MessageRepo, SyncStateRepo};
use pulse_core::testing::fixtures::{account, account_at, batch, incoming};
use pulse_storage::SqliteStore;

const PEER: &str = "anna@peer.example";

/// Row count of `table` (a literal from this file, never user input).
async fn count(store: &SqliteStore, table: &'static str) -> i64 {
    store
        .database()
        .call(move |conn| {
            Ok(
                conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?,
            )
        })
        .await
        .unwrap()
}

async fn fts_hits(store: &SqliteStore, word: &'static str) -> i64 {
    store
        .database()
        .call(move |conn| {
            Ok(conn.query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1",
                [word],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn a_failing_message_rolls_back_the_whole_batch() {
    let store = SqliteStore::open_in_memory().unwrap();
    let account = account();
    store.insert_account(&account).await.unwrap();

    let first = incoming(
        "<1@peer.example>",
        PEER,
        &[&account.address.to_string()],
        1_000,
    );
    let mut second = incoming(
        "<2@peer.example>",
        PEER,
        &[&account.address.to_string()],
        2_000,
    );
    second.attachments.push(AttachmentMeta {
        part_path: "2".into(),
        file_name: "big.bin".into(),
        mime_type: "application/octet-stream".into(),
        size: u64::MAX,
    });
    let cursor = FolderCursor::new(account.id, "INBOX", 1, 10);

    let error = store
        .ingest(&batch(&account, vec![first, second], Some(cursor)))
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Storage(_)), "{error:?}");
    assert_eq!(count(&store, "messages").await, 0);
    assert_eq!(count(&store, "conversations").await, 0);
    assert_eq!(count(&store, "contacts").await, 0);
    assert!(store.cursor(account.id, "INBOX").await.unwrap().is_none());
    assert!(store.contacts("", 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn full_text_index_follows_ingest_and_account_deletion() {
    let store = SqliteStore::open_in_memory().unwrap();
    let account = account();
    store.insert_account(&account).await.unwrap();
    let mut message = incoming("<1@peer.example>", PEER, &["me@pulse.example"], 1_000);
    message.subject = Some("Zeppelin schedule".into());
    store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(fts_hits(&store, "zeppelin").await, 1);

    pulse_core::testing::delete_whole(&store, account.id, 500)
        .await
        .unwrap();

    assert_eq!(fts_hits(&store, "zeppelin").await, 0);
    assert_eq!(count(&store, "messages").await, 0);
}

#[tokio::test]
async fn duplicate_account_errors_say_what_collided() {
    let store = SqliteStore::open_in_memory().unwrap();
    let original = account();
    store.insert_account(&original).await.unwrap();

    let mut same_id = account_at("other@pulse.example");
    same_id.id = original.id;
    let by_id = store.insert_account(&same_id).await.unwrap_err();
    let by_address = store.insert_account(&account()).await.unwrap_err();

    assert!(
        matches!(&by_id, CoreError::Validation(text) if text == "this account already exists"),
        "{by_id:?}"
    );
    assert!(
        matches!(&by_address, CoreError::Validation(text)
            if text == "an account with this address already exists"),
        "{by_address:?}"
    );
}
