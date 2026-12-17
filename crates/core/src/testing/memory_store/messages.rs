//! [`MessageRepo`] of the in-memory store: ingest and paging.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::to_usize;
use crate::model::{Attachment, IngestBatch, IngestOutcome, Message, MessageLocation};
use crate::ports::MessageRepo;
use crate::rules::conversation_title;
use crate::{AttachmentId, BlobId, ConversationId, CoreError, CoreResult, MessageId, Timestamp};

#[async_trait]
impl MessageRepo for InMemoryStore {
    async fn ingest(&self, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
        let mut state = self.lock();
        state.require_account(batch.account_id)?;
        let mut outcome = IngestOutcome::default();
        for filed in &batch.messages {
            let existing = state
                .messages
                .iter()
                .find(|m| {
                    m.account_id == batch.account_id
                        && m.message_id_header == filed.message_id_header
                })
                .map(|message| message.id);
            let message_id = if let Some(id) = existing {
                outcome.duplicates += 1;
                id
            } else {
                if let Some(peer) = &filed.filing.peer {
                    state.upsert_contact(peer);
                }
                let title = conversation_title(&filed.filing, &filed.incoming);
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
                let incoming = &filed.incoming;
                conversation.record_message(
                    filed.filing.direction,
                    filed.filing.kind,
                    incoming.seen,
                    incoming.date,
                );
                let conversation_id = conversation.id;
                let message = Message::from_filed(filed, batch.account_id, conversation_id);
                let id = message.id;
                state.messages.push(message);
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
                }
            }
        }
        if let Some(cursor) = &batch.cursor {
            state
                .cursors
                .retain(|c| !(c.account_id == cursor.account_id && c.folder == cursor.folder));
            state.cursors.push(cursor.clone());
        }
        Ok(outcome)
    }

    async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<Message>> {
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
            })
            .map(|(index, m)| (m.date, index, m))
            .collect();
        // Newest first, keep `limit`, then flip to oldest first.
        page.sort_by_key(|entry| Reverse((entry.0, entry.1)));
        page.truncate(to_usize(limit));
        page.reverse();
        Ok(page.into_iter().map(|(_, _, m)| m.clone()).collect())
    }

    async fn message(&self, id: MessageId) -> CoreResult<Message> {
        self.lock()
            .messages
            .iter()
            .find(|message| message.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("message".into()))
    }

    // [plan:locations-fake]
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
    // [/plan:locations-fake]

    // [plan:attachment-fake]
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
        blob: Option<BlobId>,
    ) -> CoreResult<Option<BlobId>> {
        let mut state = self.lock();
        let attachment = state
            .messages
            .iter_mut()
            .flat_map(|message| &mut message.attachments)
            .find(|attachment| attachment.id == id)
            .ok_or_else(|| CoreError::NotFound("attachment".into()))?;
        Ok(std::mem::replace(&mut attachment.blob, blob))
    }
    // [/plan:attachment-fake]
}
