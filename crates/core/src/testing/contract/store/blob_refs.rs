//! Attachment cache cases of the [`Store`] contract (spec §6).

use super::drafts::{draft, queued};
use super::messages::with_attachment;
use super::setup;
use crate::model::DownloadedBlob;
use crate::ports::Store;
use crate::testing::fixtures::mailbox;
use crate::{AttachmentId, BlobId, Timestamp};

/// Downloads `attachment` (a blob of `bytes`) at `at` milliseconds.
async fn downloaded(store: &dyn Store, attachment: AttachmentId, bytes: u64, at: i64) -> BlobId {
    let blob = BlobId::new();
    store
        .set_attachment_blob(
            attachment,
            Some(DownloadedBlob { blob, bytes }),
            Timestamp::from_millis(at),
        )
        .await
        .unwrap();
    blob
}

/// Eviction forgets the least recently used downloads until the rest fit,
/// and a touched download counts as recently used.
pub async fn the_least_recently_used_attachments_are_evicted_first(store: &dyn Store) {
    let account = setup(store).await;
    let first = with_attachment(store, &account, "e1@pulse.example").await;
    let second = with_attachment(store, &account, "e2@pulse.example").await;
    let third = with_attachment(store, &account, "e3@pulse.example").await;
    let first_blob = downloaded(store, first, 40, 1).await;
    let second_blob = downloaded(store, second, 30, 2).await;
    let third_blob = downloaded(store, third, 50, 3).await;
    store
        .touch_attachment(first, Timestamp::from_millis(4))
        .await
        .unwrap();

    assert_eq!(
        store.evict_attachments(90, &[]).await.unwrap(),
        vec![second_blob]
    );
    assert_eq!(store.attachment(second).await.unwrap().blob, None);
    assert_eq!(
        store.attachment(first).await.unwrap().blob,
        Some(first_blob)
    );
    assert!(store.evict_attachments(90, &[]).await.unwrap().is_empty());

    let mut rest = store.evict_attachments(0, &[]).await.unwrap();
    rest.sort();
    let mut expected = vec![first_blob, third_blob];
    expected.sort();
    assert_eq!(rest, expected);
    assert_eq!(store.attachment(third).await.unwrap().blob, None);
    // A touch of an attachment that is not downloaded changes nothing.
    store
        .touch_attachment(third, Timestamp::from_millis(5))
        .await
        .unwrap();
    assert_eq!(store.attachment(third).await.unwrap().blob, None);
}

/// A kept attachment (a download in flight) is never evicted, however
/// old, and counts before the others.
pub async fn kept_attachments_are_never_evicted(store: &dyn Store) {
    let account = setup(store).await;
    let old = with_attachment(store, &account, "k1@pulse.example").await;
    let recent = with_attachment(store, &account, "k2@pulse.example").await;
    let old_blob = downloaded(store, old, 40, 1).await;
    let recent_blob = downloaded(store, recent, 30, 2).await;

    assert_eq!(
        store.evict_attachments(50, &[old]).await.unwrap(),
        vec![recent_blob]
    );
    assert_eq!(store.attachment(old).await.unwrap().blob, Some(old_blob));
    assert!(store.evict_attachments(0, &[old]).await.unwrap().is_empty());
    assert_eq!(
        store.evict_attachments(0, &[]).await.unwrap(),
        vec![old_blob]
    );
}

/// Outbox MIME and draft files are not attachments: never counted, never
/// evicted.
pub async fn eviction_never_touches_outbox_or_draft_files(store: &dyn Store) {
    let account = setup(store).await;
    let job = queued(store, &account, "q1@pulse.example", 1_000).await;
    let chat = store
        .open_direct(
            account.id,
            &mailbox("ben@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let saved = draft(&account, chat.id, "Later", 2);
    store.save_draft(&saved).await.unwrap();

    assert!(store.evict_attachments(0, &[]).await.unwrap().is_empty());
    let kept = store
        .job_for_message(job.message_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.mime_blob, job.mime_blob);
    assert_eq!(store.draft(chat.id).await.unwrap(), Some(saved));
}

/// `blobs_in_use` lists every blob a row refers to, of every kind, also of
/// an account being deleted.
pub async fn blobs_in_use_lists_every_reference(store: &dyn Store) {
    let account = setup(store).await;
    let attachment = with_attachment(store, &account, "u1@pulse.example").await;
    let download = downloaded(store, attachment, 1, 1).await;
    let job = queued(store, &account, "u2@pulse.example", 2_000).await;
    let saved = draft(&account, job.conversation_id, "later", 1);
    store.save_draft(&saved).await.unwrap();
    store.begin_account_deletion(account.id).await.unwrap();

    let mut in_use = store.blobs_in_use().await.unwrap();

    in_use.sort();
    let mut expected = vec![download, job.mime_blob, saved.attachments[0].blob];
    expected.sort();
    assert_eq!(in_use, expected);
}
