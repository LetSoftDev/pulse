//! Sending (spec §5, FR-04): the composer's text becomes MIME, an outbox
//! job and a local message in one transaction; retry and cancel.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Account, ConversationKey, Draft, DraftAttachment, FiledMessage, IncomingMessage, Lock,
    OutboxJob, OutboxState, OutgoingAttachment, Reaction,
};
use crate::ports::{BlobStore, Clock, QueuedSend, Store, Typed, WorkerControl};
use crate::rules::{LockState, Recipients};
use crate::services::compose::{outgoing, shown};
use crate::services::{MailWriter, SendRequest};
use crate::views::{Addressing, UnfinishedSends};
use crate::{
    AccountId, BlobId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, OutboxJobId,
    Timestamp,
};

/// `send_message`, `resend_outbox`, `confirm_outbox` and `cancel_outbox` of the facade.
pub struct SendService {
    pub(super) store: Arc<dyn Store>,
    blobs: Arc<dyn BlobStore>,
    writer: Arc<MailWriter>,
    workers: Arc<dyn WorkerControl>,
    clock: Arc<dyn Clock>,
    events: EventBus,
    /// Held while a reaction is checked and queued.
    pub(super) reacting: Mutex<()>,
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
        writer: Arc<MailWriter>,
        workers: Arc<dyn WorkerControl>,
        clock: Arc<dyn Clock>,
        events: EventBus,
    ) -> Self {
        Self {
            store,
            blobs,
            writer,
            workers,
            clock,
            events,
            reacting: Mutex::default(),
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
    /// conversation is missing. `Validation` too if it cannot go out
    /// as the user saw it, encrypted or not (`request.encrypted`): the lock
    /// changed meanwhile, or a key is missing; or from or to another address
    /// than the one they saw (`request.from`, `request.to`).
    /// A forward of a message with files goes through [`Self::forward`]:
    /// here it is refused (`Validation`).
    ///
    /// An encrypted message closes a lock the user did not set
    /// ([`ConversationRepo::set_lock`](crate::ports::ConversationRepo::set_lock)).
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
        self.deliver(request, files, None).await
    }

    /// [`Self::forward`], or the reply in `request` as a `reaction`.
    pub(super) async fn deliver(
        &self,
        request: SendRequest,
        files: Vec<OutgoingAttachment>,
        reaction: Option<Reaction>,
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
        let message = match reaction {
            Some(reaction) => message.into_reaction(reaction),
            None => message,
        };
        let bcc = message.bcc.clone();
        let written = self
            .writer
            .write(&account, conversation.lock, message, request.encrypted)
            .await?;
        let (mime, mut local) = (written.mime, written.local);
        local.bcc = bcc;
        if request.send_at.is_some() {
            // Its own date comes with its time (`OutboxJob::message_date`).
            local.date = now;
        }
        let job = self.queue(&request, &account, mime, local, now).await?;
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

    /// Stores the message of `request`, built at `now`: `mime`, its bytes,
    /// and `local`, what the chat shows.
    async fn queue(
        &self,
        request: &SendRequest,
        account: &Account,
        mime: Vec<u8>,
        local: IncomingMessage,
        now: Timestamp,
    ) -> CoreResult<OutboxJob> {
        let undo = self.store.settings().await?.undo_send;
        let mime_blob = self.blobs.put(&mime).await?;
        // Read again: building a message with large files takes a while, and
        // the window opens when the user sees it in the chat.
        let queued_at = self.clock.now();
        // A forward has nothing of the user's to put back as they typed it,
        // and a reaction does not come back.
        let returns = request.forward_of.is_none() && local.reaction.is_none();
        let send = QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(&account.own_addresses(), local),
            mime_blob,
            now,
            due: match request.send_at {
                Some(at) => at,
                None if undo => queued_at.plus(Self::UNDO_WINDOW),
                None => queued_at,
            },
            send_at: request.send_at,
            clears_draft: request.draft_revision,
            typed: returns.then(|| Typed {
                text: request.body_text.clone(),
                reply_to: request.reply_to,
                unsigned: request.unsigned,
            }),
        };
        let queued = self.store.enqueue(&send).await;
        if queued.is_err() {
            let _ = self.blobs.delete(mime_blob).await;
        }
        queued
    }

    /// See [`Pulse::recipients`](crate::facade::Pulse::recipients).
    pub async fn recipients(&self, request: &SendRequest) -> CoreResult<Addressing> {
        let shown = shown(self.store.as_ref(), request).await?;
        let stored = shown.conversation.lock;
        let writer = &self.writer;
        let lock = writer.lock(&shown.account, &shown.from, stored, &shown.recipients);
        Ok(Addressing {
            lock: lock.await?,
            from: shown.from,
            to: shown.to,
            recipients: shown.recipients,
            signature: shown.signature,
        })
    }

    /// See [`Pulse::lock_to`](crate::facade::Pulse::lock_to).
    pub async fn lock_to(
        &self,
        account: AccountId,
        from: &EmailAddress,
        address: &str,
    ) -> CoreResult<Option<LockState>> {
        let account = self.store.account(account).await?;
        let address = account.chat_with(EmailAddress::parse(address)?);
        let peer = Mailbox::new(address, None);
        let key = ConversationKey::Direct {
            peer: peer.address.clone(),
        };
        let stored = self.store.lock_of(account.id, &key).await?;
        let to = Recipients {
            to: vec![peer],
            cc: Vec::new(),
            bcc: Vec::new(),
        };
        self.writer.lock(&account, from, stored, &to).await
    }

    /// See [`Pulse::set_lock`](crate::facade::Pulse::set_lock).
    pub async fn set_lock(&self, id: ConversationId, lock: Lock) -> CoreResult<()> {
        self.store.set_lock(id, lock).await?;
        self.events
            .publish(CoreEvent::MessagesChanged { conversation: id });
        Ok(())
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
    /// job afresh and wakes the worker. `Validation` in any other state, and
    /// for a message in the clear once the lock of its chat is closed;
    /// `KeyChanged` for an encrypted one that somebody could not read by now.
    pub async fn retry(&self, id: OutboxJobId) -> CoreResult<()> {
        let mut job = self.store.outbox_job(id).await?;
        self.writer.check_again(&job).await?;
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
    /// its files and the message it answered. If it cannot come back (its
    /// files are encrypted and the key is missing, say), it stays in the
    /// chat and is not sent. A reaction is gone: nobody typed it.
    /// `Validation` if the mail may already be out.
    pub async fn cancel(&self, id: OutboxJobId) -> CoreResult<()> {
        let job = self.stop(id).await?;
        let result = self.bring_back(&job).await;
        self.publish(&job);
        // Nothing may be left that waits for a server which refused.
        self.workers.wake_outbox();
        result
    }

    /// Makes sure that nothing sends the job any more: first of all, since
    /// reading the files of its message takes a while, and may fail.
    async fn stop(&self, id: OutboxJobId) -> CoreResult<OutboxJob> {
        let mut job = self.store.outbox_job(id).await?;
        let mut asked = false;
        loop {
            match job.state {
                OutboxState::Failed => return Ok(job),
                OutboxState::Queued => {
                    job.stop_by_user()?;
                    match self.store.save_job(&job, OutboxState::Queued).await {
                        Ok(()) => return Ok(job),
                        // An attempt began meanwhile: it can be stopped too.
                        Err(CoreError::Validation(_) | CoreError::NotFound(_)) => {}
                        Err(error) => return Err(error),
                    }
                }
                OutboxState::Sending if !asked => {
                    self.workers.stop_send(id).await;
                    asked = true;
                }
                _ => return Err(too_late()),
            }
            job = match self.store.outbox_job(id).await {
                // Sent before it could be stopped.
                Err(CoreError::NotFound(_)) => return Err(too_late()),
                job => job?,
            };
        }
    }

    async fn bring_back(&self, job: &OutboxJob) -> CoreResult<()> {
        let message = self.store.message(job.message_id).await?;
        if message.reaction.is_some() {
            let mime_blob = self.store.cancel_job(job.id, None).await?;
            let _ = self.blobs.delete(mime_blob).await;
            return Ok(());
        }
        let mime = self.blobs.get(job.mime_blob).await?;
        let files = self.writer.files(&message, mime).await?;
        if message.encryption.is_some() {
            // Its text must not go out in the clear, even if the user opened
            // the lock for another message since.
            let chat = job.conversation_id;
            self.store.set_lock(chat, Lock::Closed).await?;
        }
        let mut attachments = Vec::with_capacity(files.len());
        for (meta, content) in message.attachments.iter().zip(files) {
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
            // The store puts back the text as typed, the reply target and
            // whether it was unsigned.
            reply_to: None,
            unsigned: false,
            from: Some(message.from.address.clone()),
            // A thread has no use for it.
            to: message.to.first().map(|to| to.address.clone()),
            bcc: message.bcc.clone(),
            attachments,
            updated_at: self.clock.now(),
        };
        match self.store.cancel_job(job.id, Some(&returned)).await {
            Ok(mime_blob) => {
                let _ = self.blobs.delete(mime_blob).await;
                Ok(())
            }
            Err(error) => {
                for attachment in returned.attachments {
                    let _ = self.blobs.delete(attachment.blob).await;
                }
                Err(error)
            }
        }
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
