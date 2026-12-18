//! Message paging cases of the [`Store`] contract.

use super::setup;
use crate::model::{Account, AttachmentMeta, DownloadedBlob};
use crate::ports::Store;
use crate::testing::delete_whole;
use crate::testing::fixtures::{OWNER, account_at, batch, incoming};
use crate::{AttachmentId, BlobId, ConversationId, CoreError, MessageId, Timestamp};

/// Pages hold the newest messages before a given message, returned oldest
/// first. Messages sharing a date are never skipped (Date headers have
/// one-second resolution, so ties are common).
pub async fn messages_page_is_oldest_first_and_paginates(store: &dyn Store) {
    let account = setup(store).await;
    let messages = vec![
        incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000),
        incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000),
        incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
        incoming("b2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
    ];
    let id = store
        .ingest(&batch(&account, messages, None))
        .await
        .unwrap()
        .conversations[0];

    let headers = |page: &[crate::model::Message]| {
        page.iter()
            .map(|m| m.message_id_header.clone())
            .collect::<Vec<_>>()
    };
    // Same date: storage (ingest) order decides, so a2 comes before b2.
    let newest = store.messages_page(id, None, 2).await.unwrap();
    assert_eq!(
        headers(&newest),
        vec!["b2@pulse.example", "a3@pulse.example"]
    );
    let older = store
        .messages_page(id, Some(newest[0].id), 2)
        .await
        .unwrap();
    assert_eq!(
        headers(&older),
        vec!["a1@pulse.example", "a2@pulse.example"],
        "the tie with b2 is kept"
    );
    let oldest = store.messages_page(id, Some(older[0].id), 2).await.unwrap();
    assert!(oldest.is_empty());

    assert!(
        store
            .messages_page(ConversationId::new(), None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .messages_page(id, Some(MessageId::new()), 10)
            .await
            .unwrap()
            .is_empty(),
        "unknown `before`"
    );
}

/// Stores a message from Anna to `account` with one attachment; returns
/// the attachment's id.
pub(super) async fn with_attachment(
    store: &dyn Store,
    account: &Account,
    id: &str,
) -> AttachmentId {
    let mut message = incoming(id, "anna@pulse.example", &[account.address.as_str()], 1_000);
    message.attachments = vec![AttachmentMeta {
        part_path: "2".into(),
        file_name: "plan.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 3,
    }];
    let outcome = store
        .ingest(&batch(account, vec![message], None))
        .await
        .unwrap();
    store
        .message(outcome.inserted[0])
        .await
        .unwrap()
        .attachments[0]
        .id
}

/// A downloaded attachment is linked to its blob, the link can be
/// replaced or removed, and each change returns the blob it replaced.
pub async fn attachment_blob_can_be_linked_and_unlinked(store: &dyn Store) {
    let account = setup(store).await;
    let id = with_attachment(store, &account, "a1@pulse.example").await;
    let attachment = store.attachment(id).await.unwrap();
    assert_eq!(attachment.meta.file_name, "plan.pdf");
    assert_eq!(attachment.blob, None);

    let (first, second) = (BlobId::new(), BlobId::new());
    let now = Timestamp::from_millis(1_000);
    let downloaded = |blob| Some(DownloadedBlob { blob, bytes: 10 });
    assert_eq!(
        store
            .set_attachment_blob(id, downloaded(first), now)
            .await
            .unwrap(),
        None
    );
    assert_eq!(store.attachment(id).await.unwrap().blob, Some(first));
    let message = store.message(attachment.message_id).await.unwrap();
    assert_eq!(message.attachments[0].blob, Some(first));
    assert_eq!(
        store
            .set_attachment_blob(id, downloaded(second), now)
            .await
            .unwrap(),
        Some(first)
    );
    assert_eq!(
        store.set_attachment_blob(id, None, now).await.unwrap(),
        Some(second)
    );
    assert_eq!(store.attachment(id).await.unwrap().blob, None);

    let unknown = AttachmentId::new();
    assert!(matches!(
        store.attachment(unknown).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store
            .set_attachment_blob(unknown, downloaded(first), now)
            .await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.touch_attachment(unknown, now).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Deleting an account returns exactly the blobs its attachments used, so
/// the caller can delete the files; other accounts' blobs are untouched.
pub async fn delete_account_returns_its_blobs(store: &dyn Store) {
    let doomed = setup(store).await;
    let kept = account_at("second@pulse.example");
    store.insert_account(&kept).await.unwrap();
    let (first, second, other) = (BlobId::new(), BlobId::new(), BlobId::new());
    for (account, id, blob) in [
        (&doomed, "d1@pulse.example", Some(first)),
        (&doomed, "d2@pulse.example", Some(second)),
        (&doomed, "d3@pulse.example", None),
        (&kept, "k1@pulse.example", Some(other)),
    ] {
        let attachment = with_attachment(store, account, id).await;
        let blob = blob.map(|blob| DownloadedBlob { blob, bytes: 1 });
        store
            .set_attachment_blob(attachment, blob, Timestamp::from_millis(1))
            .await
            .unwrap();
    }

    let mut blobs = delete_whole(store, doomed.id, 2).await.unwrap();
    blobs.sort();
    let mut expected = vec![first, second];
    expected.sort();
    assert_eq!(blobs, expected);
    assert_eq!(delete_whole(store, kept.id, 2).await.unwrap(), vec![other]);
}

/// `messages` returns the stored messages among `ids`, each as `message`
/// returns it; unknown ids are skipped.
pub async fn messages_are_read_in_one_call(store: &dyn Store) {
    let account = setup(store).await;
    let mut ids = Vec::new();
    for id in ["r1@pulse.example", "r2@pulse.example", "r3@pulse.example"] {
        let attachment = with_attachment(store, &account, id).await;
        ids.push(store.attachment(attachment).await.unwrap().message_id);
    }
    let mut wanted = ids.clone();
    wanted.push(MessageId::new());

    let mut read = store.messages(&wanted).await.unwrap();

    read.sort_by_key(|message| message.message_id_header.clone());
    let mut expected = Vec::new();
    for id in &ids {
        expected.push(store.message(*id).await.unwrap());
    }
    expected.sort_by_key(|message| message.message_id_header.clone());
    assert_eq!(read, expected);
    assert!(store.messages(&[]).await.unwrap().is_empty());
}
