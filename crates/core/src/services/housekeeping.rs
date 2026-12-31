//! Collecting blob files no row refers to (plan decision 11).

use std::collections::HashSet;

use crate::ports::{BlobStore, Store};
use crate::{BlobId, CoreResult};

/// Deletes every blob no row refers to; returns how many it deleted. Such
/// files come from a cancelled `put`, a crash between a deleting
/// transaction and its file deletes, or a file attached to a draft that
/// was never saved.
///
/// Call it only while nothing writes blobs: at start, before the workers
/// and the facade exist. A `put` in flight has no row yet and would be
/// taken for an orphan.
///
/// # Errors
///
/// `Storage` if the references or the files cannot be listed; a file
/// that cannot be deleted is skipped (the next start tries again).
pub async fn collect_orphan_blobs(store: &dyn Store, blobs: &dyn BlobStore) -> CoreResult<u32> {
    let in_use: HashSet<BlobId> = store.blobs_in_use().await?.into_iter().collect();
    let mut collected = 0_u32;
    for blob in blobs.ids().await? {
        if !in_use.contains(&blob) && blobs.delete(blob).await.is_ok() {
            collected = collected.saturating_add(1);
        }
    }
    Ok(collected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AttachmentMeta, DownloadedBlob, Draft, DraftAttachment};
    use crate::ports::{AccountRepo, DraftRepo, MessageRepo};
    use crate::testing::fixtures::{OWNER, account, batch, incoming};
    use crate::testing::{InMemoryBlobStore, InMemoryStore};
    use crate::{CoreError, Timestamp};

    #[tokio::test]
    async fn orphans_are_deleted_and_referenced_blobs_kept() {
        let store = InMemoryStore::new();
        let blobs = InMemoryBlobStore::new();
        let account = account();
        store.insert_account(&account).await.unwrap();
        let mut message = incoming("o1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        message.attachments = vec![AttachmentMeta {
            part_path: "2".into(),
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 1,
        }];
        let stored = store
            .ingest(&batch(&account, vec![message], None))
            .await
            .unwrap();
        let attachment = store.message(stored.inserted[0]).await.unwrap().attachments[0].id;
        let downloaded = blobs.put(b"download").await.unwrap();
        store
            .set_attachment_blob(
                attachment,
                Some(DownloadedBlob {
                    blob: downloaded,
                    bytes: 8,
                }),
                Timestamp::from_millis(1),
            )
            .await
            .unwrap();
        let draft_file = blobs.put(b"draft").await.unwrap();
        store
            .save_draft(&Draft {
                conversation_id: stored.conversations[0],
                account_id: account.id,
                body_text: "later".into(),
                reply_to: None,
                bcc: Vec::new(),
                attachments: vec![DraftAttachment {
                    file_name: "notes.txt".into(),
                    mime_type: "text/plain".into(),
                    size: 5,
                    blob: draft_file,
                }],
                updated_at: Timestamp::from_millis(2),
                from: None,
                to: None,
                unsigned: false,
            })
            .await
            .unwrap();
        let orphans = [
            blobs.put(b"never saved").await.unwrap(),
            blobs.put(b"left by a crash").await.unwrap(),
        ];

        let collected = collect_orphan_blobs(&store, &blobs).await.unwrap();

        assert_eq!(collected, 2);
        for orphan in orphans {
            assert!(matches!(
                blobs.get(orphan).await,
                Err(CoreError::NotFound(_))
            ));
        }
        assert_eq!(blobs.get(downloaded).await.unwrap(), b"download");
        assert_eq!(blobs.get(draft_file).await.unwrap(), b"draft");
    }
}
