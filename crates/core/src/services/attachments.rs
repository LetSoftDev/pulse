//! Downloading attachments on demand, within the cache limit (spec §6).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{Attachment, DownloadedBlob, Message, OutgoingAttachment};
use crate::ports::{BlobStore, Clock, MailSessions, MimeCodec, Store, on_session};
use crate::services::download_locks::DownloadLocks;
use crate::services::server_fetch::{MAX_FETCH_BYTES, fetch_part_of, fetch_whole};
use crate::{AttachmentId, BlobId, CoreError, CoreResult, MessageId};

/// Downloads attachments and keeps the downloads under the user's cache
/// limit.
pub struct AttachmentService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    codec: Arc<dyn MimeCodec>,
    sessions: Arc<dyn MailSessions>,
    clock: Arc<dyn Clock>,
    events: EventBus,
    /// Downloads in flight: one at a time per attachment, and never
    /// evicted by another download's [`Self::fit_cache`].
    locks: DownloadLocks,
}

impl AttachmentService {
    /// The service over these ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        codec: Arc<dyn MimeCodec>,
        sessions: Arc<dyn MailSessions>,
        clock: Arc<dyn Clock>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            codec,
            sessions,
            clock,
            events,
            locks: DownloadLocks::default(),
        }
    }

    /// See [`Pulse::download_attachment`](crate::facade::Pulse::download_attachment).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn download(&self, id: AttachmentId) -> CoreResult<Attachment> {
        // A second download of the same attachment waits and then finds
        // the file: fetching it again would replace, and delete, the file
        // the first one returned. The attachment stays pinned in the
        // cache until this download returns.
        let _guard = self.locks.lock(id).await;
        self.ensure(id).await
    }

    /// See [`Pulse::attachment_content`](crate::facade::Pulse::attachment_content).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn content(&self, id: AttachmentId) -> CoreResult<Vec<u8>> {
        // The file is read before the guard drops: until then no other
        // download's `fit_cache` may evict it.
        let _guard = self.locks.lock(id).await;
        let attachment = self.ensure(id).await?;
        let blob = attachment
            .blob
            .ok_or_else(|| CoreError::NotFound("the attachment's file".into()))?;
        self.blobs.get(blob).await
    }

    /// Every file of `message` with its content, downloaded if needed, for
    /// a forward to carry on.
    ///
    /// # Errors
    ///
    /// As [`Self::content`]; `NotFound` if the message is missing.
    pub async fn contents_of(&self, message: MessageId) -> CoreResult<Vec<OutgoingAttachment>> {
        let mut files = Vec::new();
        for attachment in self.store.message(message).await?.attachments {
            files.push(OutgoingAttachment {
                content: self.content(attachment.id).await?,
                file_name: attachment.meta.file_name,
                mime_type: attachment.meta.mime_type,
            });
        }
        Ok(files)
    }

    /// The attachment, downloaded if it was not yet (or marked used).
    /// The caller holds its download lock.
    async fn ensure(&self, id: AttachmentId) -> CoreResult<Attachment> {
        let attachment = self.store.attachment(id).await?;
        if attachment.blob.is_some() {
            self.store.touch_attachment(id, self.clock.now()).await?;
            return Ok(attachment);
        }
        let message = self.store.message(attachment.message_id).await?;
        let content = self
            .fetch_content(&message, &attachment.meta.part_path)
            .await?;
        let bytes = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let blob = self.blobs.put(&content).await?;
        let downloaded = DownloadedBlob { blob, bytes };
        match self
            .store
            .set_attachment_blob(id, Some(downloaded), self.clock.now())
            .await
        {
            // Downloads of one attachment take turns, so nothing is
            // replaced; if a file was, no one refers to it any more.
            Ok(replaced) => self.delete_blobs(replaced).await,
            Err(error) => {
                self.delete_blobs([blob]).await;
                return Err(error);
            }
        }
        self.fit_cache().await?;
        self.events.publish(CoreEvent::MessagesChanged {
            conversation: message.conversation_id,
        });
        self.store.attachment(id).await
    }

    /// Forgets the least recently used downloads beyond the user's cache
    /// limit and deletes their files. Downloads in flight are kept: their
    /// caller opens the file next. No event: an evicted file is
    /// downloaded again when it is opened.
    ///
    /// # Errors
    ///
    /// `Storage` if the settings or the attachments cannot be read.
    pub async fn fit_cache(&self) -> CoreResult<()> {
        let limit = self.store.settings().await?.attachment_cache_bytes;
        let keep = self.locks.in_flight();
        let evicted = self.store.evict_attachments(limit, &keep).await?;
        self.delete_blobs(evicted).await;
        Ok(())
    }

    /// The decoded content of the attachment at `part_path` of `message`:
    /// fetched the way the message was stored, so part numbers agree
    /// (plan decision 4), or taken from its outbox MIME before it is on
    /// the server. Decoding runs here, on the codec's blocking pool, not
    /// on the IMAP worker.
    async fn fetch_content(&self, message: &Message, part_path: &str) -> CoreResult<Vec<u8>> {
        let locations = self.store.message_locations(message.id).await?;
        if locations.is_empty() {
            let job = self
                .store
                .job_for_message(message.id)
                .await?
                .ok_or_else(|| CoreError::NotFound("the message is not on the server".into()))?;
            let mime = self.blobs.get(job.mime_blob).await?;
            return self
                .codec
                .attachment_content(mime, part_path.to_owned())
                .await;
        }
        if message.partial {
            let path = part_path.to_owned();
            let (body, encoding) =
                on_session(&*self.sessions, message.account_id, move |session| {
                    Box::pin(async move {
                        fetch_part_of(session, &locations, &path, MAX_FETCH_BYTES).await
                    })
                })
                .await?;
            self.codec.decode_part(body, encoding).await
        } else {
            let raw = on_session(&*self.sessions, message.account_id, move |session| {
                Box::pin(async move { fetch_whole(session, &locations, MAX_FETCH_BYTES).await })
            })
            .await?;
            self.codec
                .attachment_content(raw, part_path.to_owned())
                .await
        }
    }

    /// Deletes files no row refers to any more. A failure leaves an orphan
    /// file, which the next start collects; it is not the caller's error.
    async fn delete_blobs(&self, blobs: impl IntoIterator<Item = BlobId>) {
        for blob in blobs {
            let _ = self.blobs.delete(blob).await;
        }
    }
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
