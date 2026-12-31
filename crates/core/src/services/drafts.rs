//! `save_draft` and the composer's files (ADR 0009).

use std::sync::Arc;

use crate::model::{Draft, DraftAttachment, PhotoPreview};
use crate::ports::{BlobStore, MimeCodec, Store};
use crate::{ConversationId, CoreResult};

/// Keeps each conversation's unsent text and files.
pub struct DraftService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    codec: Arc<dyn MimeCodec>,
}

impl DraftService {
    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        codec: Arc<dyn MimeCodec>,
    ) -> Self {
        Self {
            store,
            blobs,
            codec,
        }
    }

    /// The conversation's draft, if any.
    pub async fn draft(&self, conversation: ConversationId) -> CoreResult<Option<Draft>> {
        self.store.draft(conversation).await
    }

    /// Stores the encrypted content of a file the user attached, for a
    /// draft to refer to. Until a saved draft refers to it, the blob is an
    /// orphan the GC may collect.
    pub async fn attach(
        &self,
        file_name: String,
        mime_type: String,
        content: &[u8],
    ) -> CoreResult<DraftAttachment> {
        Ok(DraftAttachment {
            file_name,
            mime_type,
            size: content.len() as u64,
            blob: self.blobs.put(content).await?,
        })
    }

    /// See [`Pulse::draft_photo_preview`](crate::facade::Pulse::draft_photo_preview).
    pub async fn photo_preview(&self, file: &DraftAttachment) -> CoreResult<Option<PhotoPreview>> {
        if !file.is_photo() {
            return Ok(None);
        }
        let content = self.blobs.get(file.blob).await?;
        self.codec.photo_preview(content).await
    }

    /// Saves the composer's state; an empty draft deletes it. Files the
    /// new draft dropped are deleted (a failed delete leaves an orphan for
    /// the GC).
    pub async fn save(&self, draft: &Draft) -> CoreResult<()> {
        for blob in self.store.save_draft(draft).await? {
            let _ = self.blobs.delete(blob).await;
        }
        Ok(())
    }

    /// Throws the draft and its files away.
    pub async fn discard(&self, conversation: ConversationId) -> CoreResult<()> {
        for blob in self.store.delete_draft(conversation).await? {
            let _ = self.blobs.delete(blob).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CoreError;
    use crate::Timestamp;
    use crate::ports::{AccountRepo, ConversationRepo};
    use crate::testing::fixtures::{account, mailbox};
    use crate::testing::{FakeMimeCodec, InMemoryBlobStore, InMemoryStore};

    #[tokio::test]
    async fn dropped_files_are_deleted_and_discard_deletes_the_rest() {
        let store = Arc::new(InMemoryStore::new());
        let blobs = Arc::new(InMemoryBlobStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let chat = store
            .open_direct(
                account.id,
                &mailbox("anna@pulse.example", None),
                Timestamp::from_millis(1),
            )
            .await
            .unwrap();
        let service = DraftService::new(store, blobs.clone(), Arc::new(FakeMimeCodec));
        let first = service
            .attach("a.pdf".into(), "application/pdf".into(), b"a")
            .await
            .unwrap();
        let second = service
            .attach("b.pdf".into(), "application/pdf".into(), b"b")
            .await
            .unwrap();
        let mut draft = Draft {
            conversation_id: chat.id,
            account_id: account.id,
            body_text: "hi".into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: vec![first.clone(), second.clone()],
            updated_at: Timestamp::from_millis(2),
            from: None,
            to: None,
            unsigned: false,
        };
        service.save(&draft).await.unwrap();
        draft.attachments.remove(0);
        service.save(&draft).await.unwrap();
        assert!(matches!(
            blobs.get(first.blob).await,
            Err(CoreError::NotFound(_))
        ));
        assert!(blobs.get(second.blob).await.is_ok());

        service.discard(chat.id).await.unwrap();
        assert_eq!(service.draft(chat.id).await.unwrap(), None);
        assert!(matches!(
            blobs.get(second.blob).await,
            Err(CoreError::NotFound(_))
        ));
    }
}
