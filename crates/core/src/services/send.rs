//! Sending (spec §5, FR-04): the composer's text becomes MIME, an outbox
//! job and a local message in one transaction; retry and cancel.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Draft, DraftAttachment, FiledMessage, OutboxJob, OutboxState, OutgoingAttachment,
};
use crate::ports::{BlobStore, Clock, MimeCodec, QueuedSend, Store, Typed, WorkerControl};
use crate::rules::Recipients;
use crate::services::SendRequest;
use crate::services::compose::{outgoing, recipients_of};
use crate::views::UnfinishedSends;
use crate::{AccountId, BlobId, ConversationId, CoreError, CoreResult, OutboxJobId};

/// `send_message`, `resend_outbox`, `confirm_outbox` and `cancel_outbox` of the facade.
pub struct SendService {
    store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    codec: Arc<dyn MimeCodec>,
    workers: Arc<dyn WorkerControl>,
    clock: Arc<dyn Clock>,
    events: EventBus,
}

impl SendService {
    /// How long a message waits before it goes out while
    /// [`Settings::undo_send`](crate::model::Settings::undo_send) is on:
    /// long enough to see the mistake, short enough not to notice.
    pub const UNDO_WINDOW: Duration = Duration::from_secs(5);

    /// Creates the service.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        blobs: Arc<dyn BlobStore>,
        codec: Arc<dyn MimeCodec>,
        workers: Arc<dyn WorkerControl>,
        clock: Arc<dyn Clock>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            codec,
            workers,
            clock,
            events,
        }
    }

    /// Builds the message, stores its MIME, queues it and files the local
    /// copy (`Sending`) in one transaction that also deletes the draft it
    /// was made from (`request.draft_revision`; a newer one saved
    /// meanwhile stays), then wakes the outbox worker. With *undo send* on,
    /// the job is due only after [`Self::UNDO_WINDOW`]; with
    /// `request.send_at`, at that time.
    ///
    /// The local copy is the built MIME parsed back, so the chat shows
    /// what recipients get, plus the Bcc list, which the MIME never holds.
    ///
    /// `Validation` if there is nothing to send, `send_at` has passed, both
    /// `reply_to` and `forward_of` are set, or they name a message the
    /// conversation (the account) does not hold; `NotFound` if the
    /// conversation is missing.
    /// A forward of a message with files goes through [`Self::forward`]:
    /// here it is refused (`Validation`).
    pub async fn send(&self, request: SendRequest) -> CoreResult<OutboxJobId> {
        self.forward(request, Vec::new()).await
    }

    /// [`Self::send`] with the `files` of the message `request.forward_of`
    /// names
    /// ([`AttachmentService::contents_of`](super::AttachmentService::contents_of)).
    pub async fn forward(
        &self,
        request: SendRequest,
        files: Vec<OutgoingAttachment>,
    ) -> CoreResult<OutboxJobId> {
        if !request.has_content() {
            return Err(CoreError::Validation("there is nothing to send".into()));
        }
        let conversation = self.store.conversation(request.conversation).await?;
        let account = self.store.account(conversation.account_id).await?;
        // Read for its files only: which draft the send clears is the
        // one the composer showed (`request.draft_revision`).
        let draft = self.store.draft(conversation.id).await?;
        let now = self.clock.now();
        if request.send_at.is_some_and(|at| at <= now) {
            return Err(CoreError::Validation(
                "the time to send it has passed".into(),
            ));
        }
        let message = outgoing(
            self.store.as_ref(),
            self.blobs.as_ref(),
            &request,
            &conversation,
            &account,
            request.send_at.unwrap_or(now),
            files,
        )
        .await?;
        let bcc = message.bcc.clone();
        let mime = self.codec.build(message).await?;
        let mut local = self.codec.parse(mime.clone(), now).await?;
        local.bcc = bcc;
        if request.send_at.is_some() {
            // Its own date comes with its time (`OutboxJob::message_date`).
            local.date = now;
        }
        let undo = self.store.settings().await?.undo_send;
        let mime_blob = self.blobs.put(&mime).await?;
        // Read again: building a message with large files takes a while, and
        // the window opens when the user sees it in the chat.
        let queued_at = self.clock.now();
        let send = QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(&account.address, local),
            mime_blob,
            now,
            due: match request.send_at {
                Some(at) => at,
                None if undo => queued_at.plus(Self::UNDO_WINDOW),
                None => queued_at,
            },
            send_at: request.send_at,
            clears_draft: request.draft_revision,
            typed: request.forward_of.is_none().then(|| Typed {
                text: request.body_text.clone(),
                reply_to: request.reply_to,
            }),
        };
        let job = match self.store.enqueue(&send).await {
            Ok(job) => job,
            Err(error) => {
                let _ = self.blobs.delete(mime_blob).await;
                return Err(error);
            }
        };
        let used = request.attachments.iter().map(|a| a.blob);
        let drafted = draft
            .iter()
            .flat_map(|d| d.attachments.iter().map(|a| a.blob));
        self.delete_unreferenced(conversation.id, used.chain(drafted).collect())
            .await;
        self.publish(&job);
        self.workers.wake_outbox();
        Ok(job.id)
    }

    /// See [`Pulse::recipients`](crate::facade::Pulse::recipients).
    pub async fn recipients(&self, request: &SendRequest) -> CoreResult<Recipients> {
        recipients_of(self.store.as_ref(), request).await
    }

    /// See [`Pulse::unfinished_sends`](crate::facade::Pulse::unfinished_sends).
    pub async fn unfinished(&self, account: AccountId) -> CoreResult<UnfinishedSends> {
        let queued = self.store.jobs_in_state(OutboxState::Queued).await?;
        let scheduled = queued
            .iter()
            .filter(|job| job.account_id == account && job.send_at.is_some())
            .count();
        let uncertain = OutboxState::Uncertain;
        Ok(UnfinishedSends {
            uncertain: self.store.count_jobs(account, uncertain).await?,
            scheduled: u32::try_from(scheduled).unwrap_or(u32::MAX),
        })
    }

    /// The user's "Try again" (`Failed`) or "Send again" (`Uncertain`,
    /// after the UI warned that the message may arrive twice): queues the
    /// job afresh and wakes the worker. `Validation` in any other state.
    pub async fn retry(&self, id: OutboxJobId) -> CoreResult<()> {
        let mut job = self.store.outbox_job(id).await?;
        let expected = job.state;
        job.retry_by_user(self.clock.now())?;
        self.store.save_job(&job, expected).await?;
        self.publish(&job);
        self.workers.wake_outbox();
        Ok(())
    }

    /// The user's "It arrived" on an `Uncertain` message: it counts as sent,
    /// and the worker files it as such. `Validation` in any other state.
    pub async fn confirm(&self, id: OutboxJobId) -> CoreResult<()> {
        let mut job = self.store.outbox_job(id).await?;
        let expected = job.state;
        job.confirm_by_user()?;
        self.store.save_job(&job, expected).await?;
        self.publish(&job);
        self.workers.wake_outbox();
        Ok(())
    }

    /// Cancels a job: its message leaves the chat and comes back into the
    /// conversation's draft (after any text already there), with its Bcc,
    /// its files and the message it answered. One that is being sent is stopped first.
    /// `Validation` if the mail may already be out.
    pub async fn cancel(&self, id: OutboxJobId) -> CoreResult<()> {
        let queued = self.store.outbox_job(id).await?.state == OutboxState::Queued;
        match self.try_cancel(id).await {
            // An attempt began while the files were read: that one can
            // still be stopped.
            Err(CoreError::Validation(_)) if queued => match self.try_cancel(id).await {
                // Sent meanwhile.
                Err(CoreError::NotFound(_)) => Err(too_late()),
                result => result,
            },
            result => result,
        }
    }

    async fn try_cancel(&self, id: OutboxJobId) -> CoreResult<()> {
        let mut job = self.store.outbox_job(id).await?;
        if job.state == OutboxState::Sending {
            self.workers.stop_send(id).await;
            job = match self.store.outbox_job(id).await {
                // Sent before it could be stopped.
                Err(CoreError::NotFound(_)) => return Err(too_late()),
                job => job?,
            };
        }
        if !job.can_cancel() {
            return Err(too_late());
        }
        let message = self.store.message(job.message_id).await?;
        let mime = self.blobs.get(job.mime_blob).await?;
        let mut attachments = Vec::new();
        for meta in &message.attachments {
            let content = self
                .codec
                .attachment_content(mime.clone(), meta.meta.part_path.clone())
                .await?;
            attachments.push(DraftAttachment {
                file_name: meta.meta.file_name.clone(),
                mime_type: meta.meta.mime_type.clone(),
                size: content.len() as u64,
                blob: self.blobs.put(&content).await?,
            });
        }
        let returned = Draft {
            conversation_id: job.conversation_id,
            account_id: job.account_id,
            body_text: message.body_text.clone(),
            // The store puts back the text as typed and the reply target.
            reply_to: None,
            bcc: message.bcc.clone(),
            attachments,
            updated_at: self.clock.now(),
        };
        match self.store.cancel_job(job.id, &returned).await {
            Ok(mime_blob) => {
                let _ = self.blobs.delete(mime_blob).await;
            }
            Err(error) => {
                for attachment in returned.attachments {
                    let _ = self.blobs.delete(attachment.blob).await;
                }
                return Err(error);
            }
        }
        self.publish(&job);
        // Nothing may be left that waits for a server which refused.
        self.workers.wake_outbox();
        Ok(())
    }

    /// Deletes those of `candidates` that the conversation's draft does
    /// not hold now: the MIME holds their content. A draft saved while the
    /// message was built keeps its files. A failed delete leaves an orphan
    /// for the GC, never a missing file.
    async fn delete_unreferenced(&self, conversation: ConversationId, candidates: Vec<BlobId>) {
        let kept: HashSet<BlobId> = match self.store.draft(conversation).await {
            Ok(Some(draft)) => draft.attachments.iter().map(|a| a.blob).collect(),
            Ok(None) => HashSet::new(),
            // Unknown: keep everything, the GC collects it later.
            Err(_) => return,
        };
        let unique: HashSet<BlobId> = candidates.into_iter().collect();
        for blob in unique.difference(&kept) {
            let _ = self.blobs.delete(*blob).await;
        }
    }

    fn publish(&self, job: &OutboxJob) {
        self.events.publish(CoreEvent::ConversationsChanged {
            account: job.account_id,
        });
        self.events.publish(CoreEvent::MessagesChanged {
            conversation: job.conversation_id,
        });
        self.events
            .publish(CoreEvent::OutboxStatusChanged { job: job.id });
    }
}

fn too_late() -> CoreError {
    CoreError::Validation("the message may already be on its way".into())
}

#[cfg(test)]
#[path = "send_tests.rs"]
mod tests;
