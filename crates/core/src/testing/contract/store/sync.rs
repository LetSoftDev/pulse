//! Sync-cursor cases of the [`Store`] contract.

use super::setup;
use crate::model::{FolderCursor, MessageLocation};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account_at, batch, incoming};

/// The cursor is stored with its batch; a folder reset forgets it but keeps
/// the messages.
pub async fn cursor_is_saved_with_the_batch_and_reset(store: &dyn Store) {
    let account = setup(store).await;
    let mut cursor = FolderCursor::new(account.id, "INBOX", 5, 11);
    cursor.highest_modseq = Some(u64::from(u32::MAX) + 7);
    cursor.record_backfill(3, false);
    let mut message = incoming("c1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 5,
        uid: 10,
    });
    store
        .ingest(&batch(
            &account,
            vec![message.clone()],
            Some(cursor.clone()),
        ))
        .await
        .unwrap();

    assert_eq!(
        store.cursor(account.id, "INBOX").await.unwrap(),
        Some(cursor)
    );
    assert_eq!(store.cursor(account.id, "Sent").await.unwrap(), None);

    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert_eq!(store.cursor(account.id, "INBOX").await.unwrap(), None);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 6,
        uid: 1,
    });
    let again = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(again.duplicates, 1, "messages survive a folder reset");
}

/// Saving a cursor replaces the one of the same folder; other folders and
/// other accounts' folders of the same name are untouched.
pub async fn cursor_is_replaced_per_account_and_folder(store: &dyn Store) {
    let first = setup(store).await;
    let second = account_at("second@pulse.example");
    store.insert_account(&second).await.unwrap();

    let inbox = FolderCursor::new(first.id, "INBOX", 5, 11);
    let sent = FolderCursor::new(first.id, "Sent", 2, 4);
    let other_inbox = FolderCursor::new(second.id, "INBOX", 9, 90);
    store
        .ingest(&batch(&first, Vec::new(), Some(inbox)))
        .await
        .unwrap();
    store
        .ingest(&batch(&first, Vec::new(), Some(sent.clone())))
        .await
        .unwrap();
    store
        .ingest(&batch(&second, Vec::new(), Some(other_inbox.clone())))
        .await
        .unwrap();

    let mut newer = FolderCursor::new(first.id, "INBOX", 5, 11);
    newer.high_uid = 40;
    store
        .ingest(&batch(&first, Vec::new(), Some(newer.clone())))
        .await
        .unwrap();

    assert_eq!(store.cursor(first.id, "INBOX").await.unwrap(), Some(newer));
    assert_eq!(store.cursor(first.id, "Sent").await.unwrap(), Some(sent));
    assert_eq!(
        store.cursor(second.id, "INBOX").await.unwrap(),
        Some(other_inbox)
    );
}

// [plan:locations-cases]
fn located(id: &str, folder: &str, uidvalidity: u32, uid: u32) -> crate::model::IncomingMessage {
    let mut message = incoming(id, "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: folder.into(),
        uidvalidity,
        uid,
    });
    message
}

/// One message seen in two folders (Gmail's INBOX and All Mail) has both
/// locations, each once however often it is synced; other messages' and
/// local mail's locations stay separate.
pub async fn locations_are_listed_once_per_folder(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .ingest(&batch(
            &account,
            vec![located("l1@pulse.example", "INBOX", 7, 10)],
            None,
        ))
        .await
        .unwrap();
    let id = first.inserted[0];
    for message in [
        located("l1@pulse.example", "[Gmail]/All Mail", 3, 99),
        located("l1@pulse.example", "INBOX", 7, 10),
        located("l2@pulse.example", "INBOX", 7, 11),
    ] {
        store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
    }
    let local = store
        .ingest(&batch(
            &account,
            vec![incoming(
                "l3@pulse.example",
                OWNER,
                &["anna@pulse.example"],
                2_000,
            )],
            None,
        ))
        .await
        .unwrap();

    let locations = store.message_locations(id).await.unwrap();
    let found: Vec<_> = locations
        .iter()
        .map(|location| (location.folder.as_str(), location.uidvalidity, location.uid))
        .collect();
    assert_eq!(found, [("INBOX", 7, 10), ("[Gmail]/All Mail", 3, 99)]);
    assert!(
        store
            .message_locations(local.inserted[0])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        store.message_locations(crate::MessageId::new()).await,
        Err(crate::CoreError::NotFound(_))
    ));
}

/// Resetting a folder drops its locations and keeps the message's
/// locations in other folders.
pub async fn reset_folder_drops_its_locations(store: &dyn Store) {
    let account = setup(store).await;
    let outcome = store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "INBOX", 7, 10)],
            None,
        ))
        .await
        .unwrap();
    store
        .ingest(&batch(
            &account,
            vec![located("r1@pulse.example", "Archive", 2, 5)],
            None,
        ))
        .await
        .unwrap();

    store.reset_folder(account.id, "INBOX").await.unwrap();

    let locations = store.message_locations(outcome.inserted[0]).await.unwrap();
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].folder, "Archive");
}
// [/plan:locations-cases]
