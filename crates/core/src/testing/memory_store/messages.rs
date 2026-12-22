//! [`MessageRepo`] of the in-memory store: ingest and paging.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::{State, to_usize};
use crate::model::{
    Attachment, Direction, DownloadedBlob, IngestBatch, IngestOutcome, Message, MessageLocation,
};
use crate::ports::MessageRepo;
use crate::rules::conversation_title;
use crate::{
    AccountId, AttachmentId, BlobId, ConversationId, CoreError, CoreResult, MessageId, Timestamp,
};

#[async_trait]
impl MessageRepo for InMemoryStore {
    async fn ingest(&self, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
        ingest(&mut self.lock(), batch)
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

    async fn mark_seen_on_server(
        &self,
        account: AccountId,
        folder: &str,
        uidvalidity: u32,
        uids: &[u32],
    ) -> CoreResult<Vec<ConversationId>> {
        let mut state = self.lock();
        let ids: Vec<MessageId> = state
            .locations
            .iter()
            .filter(|(owner, location, _)| {
                *owner == account
                    && location.folder == folder
                    && location.uidvalidity == uidvalidity
                    && uids.contains(&location.uid)
            })
            .map(|(_, _, id)| *id)
            .collect();
        let mut changed = Vec::new();
        for message in &mut state.messages {
            if ids.contains(&message.id)
                && message.direction == Direction::Incoming
                && !message.seen
            {
                message.seen = true;
                changed.push(message.conversation_id);
            }
        }
        for id in &changed {
            let conversation = state.conversation_mut(*id)?;
            conversation.unread_count = conversation.unread_count.saturating_sub(1);
        }
        changed.sort_unstable_by_key(ToString::to_string);
        changed.dedup();
        Ok(changed)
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

/// The contract of [`MessageRepo::ingest`] under the caller's lock; the
/// outbox files its messages with it too.
pub(super) fn ingest(state: &mut State, batch: &IngestBatch) -> CoreResult<IngestOutcome> {
    state.require_account(batch.account_id)?;
    let mut outcome = IngestOutcome::default();
    for filed in &batch.messages {
        let existing = state
            .messages
            .iter()
            .find(|m| {
                m.account_id == batch.account_id && m.message_id_header == filed.message_id_header
            })
            .map(|message| {
                (
                    message.id,
                    message.seen && message.direction == Direction::Incoming,
                )
            });
        // Read here but not on the server at this new location: a read
        // mark a folder reset dropped. It is queued again.
        let requeue = existing.is_some_and(|(_, read)| read) && !filed.incoming.seen;
        let message_id = if let Some((id, _)) = existing {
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
                if requeue {
                    state
                        .seen_pending
                        .push((batch.account_id, location.clone()));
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
