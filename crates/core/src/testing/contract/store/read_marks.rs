//! Read-mark cases of the [`Store`] contract: a mark a folder reset forgot
//! is queued again when the message comes back.

use super::setup;
use super::sync::located;
use crate::model::MessageLocation;
use crate::ports::Store;
use crate::testing::fixtures::batch;

/// A message read in Pulse that comes back at a new location unread on
/// the server (its folder's UIDVALIDITY changed, which dropped the queued
/// mark) gets its read mark queued again; one the server has read, or one
/// unread here, does not.
pub async fn a_read_message_found_again_unread_queues_its_mark(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .ingest(&batch(
            &account,
            vec![
                located("r1@pulse.example", "INBOX", 7, 10),
                located("r2@pulse.example", "INBOX", 7, 11),
            ],
            None,
        ))
        .await
        .unwrap();
    store.mark_read(first.conversations[0]).await.unwrap();
    store.reset_folder(account.id, "INBOX").await.unwrap();
    let mut seen_there = located("r2@pulse.example", "INBOX", 8, 2);
    seen_there.seen = true;

    store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "INBOX", 8, 1), seen_there],
            None,
        ))
        .await
        .unwrap();

    assert_eq!(
        store.seen_to_push(account.id).await.unwrap(),
        vec![MessageLocation {
            folder: "INBOX".into(),
            uidvalidity: 8,
            uid: 1,
        }]
    );
    let unread = store
        .ingest(&batch(
            &account,
            vec![located("r3@pulse.example", "INBOX", 8, 3)],
            None,
        ))
        .await
        .unwrap();
    assert_eq!(unread.inserted.len(), 1);
    store
        .ingest(&batch(
            &account,
            vec![located("r3@pulse.example", "Archive", 1, 1)],
            None,
        ))
        .await
        .unwrap();
    assert_eq!(store.seen_to_push(account.id).await.unwrap().len(), 1);
}
