//! Sync-cursor cases of the [`Store`] contract.

use super::setup;
use crate::model::{FolderCursor, MessageLocation};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};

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
