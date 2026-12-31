//! [`MessageRepo`] of the in-memory store: ingest and paging.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::blocked_senders::record_new;
use super::marks::{meet_copy, push_new};
use super::state::{State, to_usize};
use crate::model::{
    Attachment, ConversationKey, DownloadedBlob, FiledMessage, IngestBatch, IngestOutcome, Mark,
    Message, MessageContent, MessageLocation, Reaction,
};
use crate::ports::MessageRepo;
use crate::rules::{StoredCopy, apart_from, conversation_title};
use crate::{
    AccountId, AttachmentId, BlobId, ConversationId, CoreError, CoreResult, MessageId, Timestamp,
};

#[async_trait]
impl MessageRepo for InMemoryStore {
    async fn ingest(&self, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
        ingest(&mut self.lock(), batch)
    }

    async fn has_outgoing(&self, conversation: ConversationId) -> CoreResult<bool> {
        Ok(self.lock().messages.iter().any(|message| {
            message.conversation_id == conversation
                && message.is_outgoing()
                && message.reaction.is_none()
        }))
    }

    async fn reactions_to(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>> {
        let state = self.lock();
        let is_on = |message: &&Message| {
            let target = state.target_of(message);
            target.is_some_and(|target| ids.contains(&target.id))
        };
        let mut found: Vec<Message> = state.messages.iter().filter(is_on).cloned().collect();
        // Stable, so equal dates keep the storage order.
        found.sort_by_key(|message| message.date);
        Ok(found)
    }

    async fn own_reactions(&self, limit: u32) -> CoreResult<Vec<Reaction>> {
        let state = self.lock();
        let mut own: Vec<&Message> = state.messages.iter().filter(|m| m.is_outgoing()).collect();
        own.sort_by_key(|message| Reverse(message.date));
        let mut found: Vec<Reaction> = Vec::new();
        for reaction in own
            .into_iter()
            .filter_map(|message| message.reaction.clone())
        {
            if !found.contains(&reaction) {
                found.push(reaction);
            }
        }
        found.truncate(limit as usize);
        Ok(found)
    }

    async fn message_ids(&self, conversation: ConversationId) -> CoreResult<Vec<MessageId>> {
        let state = self.lock();
        let mut found: Vec<&Message> = state
            .messages
            .iter()
            .filter(|message| message.conversation_id == conversation)
            .collect();
        // Stable, so equal dates keep the storage order.
        found.sort_by_key(|message| message.date);
        Ok(found.into_iter().map(|message| message.id).collect())
    }

    async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<Message>> {
        // The real store reads on another thread: a caller that expects the
        // page at once would work only here.
        tokio::task::yield_now().await;
        let state = self.lock();
        // Conversation order is (date, storage order); the index in
        // `messages` is the storage order, like `seq` in SQLite.
        let position = |index: usize, message: &Message| (message.date, index);
        let boundary = match before {
            None => None,
            Some(before) => match state
                .messages
                .iter()
                .enumerate()
                .find(|(_, m)| m.id == before)
            {
                Some((index, message)) if message.conversation_id == conversation => {
                    Some(position(index, message))
                }
                _ => return Ok(Vec::new()),
            },
        };
        let mut page: Vec<(Timestamp, usize, &Message)> = state
            .messages
            .iter()
            .enumerate()
            .filter(|(index, m)| {
                m.conversation_id == conversation
                    && boundary.is_none_or(|boundary| position(*index, m) < boundary)
                    && state.target_of(m).is_none()
            })
            .map(|(index, m)| (m.date, index, m))
            .collect();
        // Newest first, keep `limit`, then flip to oldest first.
        page.sort_by_key(|entry| Reverse((entry.0, entry.1)));
        page.truncate(to_usize(limit));
        page.reverse();
        Ok(page.into_iter().map(|(_, _, m)| m.clone()).collect())
    }

    async fn messages(&self, ids: &[MessageId]) -> CoreResult<Vec<Message>> {
        let state = self.lock();
        if ids.iter().any(|id| state.unreadable_rows.contains(id)) {
            return Err(CoreError::Storage("the message row is damaged".into()));
        }
        Ok(state
            .messages
            .iter()
            .filter(|message| ids.contains(&message.id))
            .cloned()
            .collect())
    }

    async fn message(&self, id: MessageId) -> CoreResult<Message> {
        let mut state = self.lock();
        state.message_reads += 1;
        if state.unreadable_rows.contains(&id) {
            return Err(CoreError::Storage("the message row is damaged".into()));
        }
        state
            .messages
            .iter()
            .find(|message| message.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("message".into()))
    }

    async fn set_message_content(
        &self,
        id: MessageId,
        content: &MessageContent,
    ) -> CoreResult<Vec<BlobId>> {
        let mut state = self.lock();
        let message = state
            .messages
            .iter_mut()
            .find(|message| message.id == id)
            .ok_or_else(|| CoreError::NotFound("message".into()))?;
        let conversation = message.conversation_id;
        let was_unread = message.is_unread();
        let old_subject = std::mem::replace(&mut message.subject, content.subject.clone());
        message.body_text.clone_from(&content.body_text);
        message.quoted_text.clone_from(&content.quoted_text);
        message.reaction.clone_from(&content.reaction);
        message.body_html.clone_from(&content.body_html);
        message.html_omitted = content.html_omitted;
        message.encryption = content.encryption;
        message.content_digest = content.digest;
        message.quotable = content.quotable;
        message.partial = false;
        let read = was_unread && !message.is_unread();
        let files = content.attachments.iter().cloned();
        let files = files.map(|meta| Attachment::from_meta(meta, id)).collect();
        let replaced = std::mem::replace(&mut message.attachments, files);
        for file in &replaced {
            state.cached.remove(&file.id);
        }
        let conversation = state.conversation_mut(conversation)?;
        conversation.unread_count -= u32::from(read);
        let thread = matches!(conversation.key, ConversationKey::Thread { .. });
        if thread && conversation.title == old_subject {
            conversation.title.clone_from(&content.subject);
        }
        let id = conversation.id;
        if content.encryption.is_some() {
            state.close_lock(id)?;
        }
        Ok(replaced.into_iter().filter_map(|file| file.blob).collect())
    }

    async fn message_locations(&self, id: MessageId) -> CoreResult<Vec<MessageLocation>> {
        let state = self.lock();
        if !state.messages.iter().any(|message| message.id == id) {
            return Err(CoreError::NotFound("message".into()));
        }
        let mut locations: Vec<MessageLocation> = state
            .locations
            .iter()
            .filter(|(_, _, message)| *message == id)
            .map(|(_, location, _)| location.clone())
            .collect();
        locations.sort_by(|a, b| {
            (&a.folder, a.uidvalidity, a.uid).cmp(&(&b.folder, b.uidvalidity, b.uid))
        });
        Ok(locations)
    }

    async fn attachment(&self, id: AttachmentId) -> CoreResult<Attachment> {
        self.lock()
            .messages
            .iter()
            .flat_map(|message| &message.attachments)
            .find(|attachment| attachment.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("attachment".into()))
    }

    async fn set_attachment_blob(
        &self,
        id: AttachmentId,
        blob: Option<DownloadedBlob>,
        now: Timestamp,
    ) -> CoreResult<Option<BlobId>> {
        let mut state = self.lock();
        let attachment = state
            .attachment_mut(id)
            .ok_or_else(|| CoreError::NotFound("attachment".into()))?;
        let previous = std::mem::replace(&mut attachment.blob, blob.map(|blob| blob.blob));
        match blob {
            Some(blob) => {
                state.cached.insert(id, (blob.bytes, now));
            }
            None => {
                state.cached.remove(&id);
            }
        }
        Ok(previous)
    }

    async fn touch_attachment(&self, id: AttachmentId, now: Timestamp) -> CoreResult<()> {
        let mut state = self.lock();
        let attachment = state
            .attachment_mut(id)
            .ok_or_else(|| CoreError::NotFound("attachment".into()))?;
        if attachment.blob.is_some()
            && let Some((_, used_at)) = state.cached.get_mut(&id)
        {
            *used_at = now;
        }
        Ok(())
    }

    async fn delete_messages(&self, ids: &[MessageId]) -> CoreResult<Vec<BlobId>> {
        super::deletion::delete_messages(&mut self.lock(), ids)
    }
}

/// The message stored under the Message-ID of `filed`.
fn stored_copy(
    state: &State,
    account: AccountId,
    filed: &FiledMessage,
) -> Option<(MessageId, StoredCopy)> {
    let message = state.messages.iter().find(|message| {
        message.account_id == account && message.message_id_header == filed.message_id_header
    })?;
    let copy = StoredCopy {
        direction: message.direction,
        from: message.from.address.clone(),
        date: message.date,
        body_text: message.body_text.clone(),
    };
    Some((message.id, copy))
}

/// The contract of [`MessageRepo::ingest`] under the caller's lock; the
/// outbox files its messages with it too.
pub(super) fn ingest(state: &mut State, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
    state.require_account(batch.account_id)?;
    let mut outcome = IngestOutcome::default();
    for filed in &batch.messages {
        let apart = stored_copy(state, batch.account_id, filed)
            .and_then(|(_, stored)| apart_from(&stored, filed));
        let filed = apart.as_ref().unwrap_or(filed);
        let existing = stored_copy(state, batch.account_id, filed).map(|(id, _)| id);
        let message_id = if let Some(id) = existing {
            outcome.duplicates += 1;
            id
        } else {
            if let Some(peer) = &filed.filing.peer {
                state.upsert_contact(peer);
            }
            let title = conversation_title(&filed.filing, filed.incoming.subject.as_deref());
            let index = state.conversation_index(
                batch.account_id,
                &filed.filing.key,
                title,
                batch.received_at,
            );
            let conversation = &mut state.conversations[index];
            if let Some(peer) = &filed.filing.peer {
                conversation.update_title_from_peer(peer);
            }
            let conversation_id = conversation.id;
            record_new(state, conversation_id, filed)?;
            let message = Message::from_filed(filed, batch.account_id, conversation_id);
            let id = message.id;
            let encrypted = message.encryption.is_some();
            state.messages.push(message);
            if encrypted {
                state.close_lock(conversation_id)?;
            }
            outcome.inserted.push(id);
            if !outcome.conversations.contains(&conversation_id) {
                outcome.conversations.push(conversation_id);
            }
            id
        };
        if let Some(location) = &filed.incoming.location {
            let known = state
                .locations
                .iter()
                .any(|(account, known, _)| *account == batch.account_id && known == location);
            if !known {
                state
                    .locations
                    .push((batch.account_id, location.clone(), message_id));
                let flags = filed.incoming.flags();
                for mark in Mark::ALL {
                    let key = (batch.account_id, location.clone(), mark);
                    state.server_marks.insert(key, mark.is_in(flags));
                }
                if existing.is_some() {
                    let changed = meet_copy(state, batch.account_id, location, message_id, flags)?;
                    push_new(&mut outcome.remarked, changed);
                }
            }
            state.unreadable.retain(|(account, known)| {
                !(*account == batch.account_id && known.location == *location)
            });
        }
    }
    for unreadable in &batch.unreadable {
        let same_place = |(account, known): &(AccountId, crate::model::UnreadableMessage)| {
            *account == batch.account_id && known.location == unreadable.location
        };
        let stored = state.unreadable.iter().find(|entry| same_place(entry));
        // A fresh first failure never restarts a record's retries.
        if stored.is_some_and(|entry| entry.1.attempts > unreadable.attempts) {
            continue;
        }
        let arrived = unreadable.arrived || stored.is_some_and(|entry| entry.1.arrived);
        let mut kept = unreadable.clone().with_arrived(arrived);
        if let Some((_, known)) = stored {
            // Its age still counts from the first time it was found.
            kept.found_at = kept.found_at.min(known.found_at);
        }
        state.unreadable.retain(|entry| !same_place(entry));
        state.unreadable.push((batch.account_id, kept));
    }
    if let Some(cursor) = &batch.cursor {
        state
            .cursors
            .retain(|c| !(c.account_id == cursor.account_id && c.folder == cursor.folder));
        state.cursors.push(cursor.clone());
    }
    Ok(outcome)
}
