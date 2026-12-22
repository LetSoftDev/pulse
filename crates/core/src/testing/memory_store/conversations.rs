//! [`ConversationRepo`] of the in-memory store.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::to_usize;
use crate::model::{
    Category, CategorySource, Conversation, ConversationKey, Direction, Message, MessageLocation,
};
use crate::ports::ConversationRepo;
use crate::views::{ChatListItem, ChatListQuery, preview_of};
use crate::{AccountId, BlobId, ConversationId, CoreResult, Mailbox, MessageId, Timestamp};

#[async_trait]
impl ConversationRepo for InMemoryStore {
    async fn open_direct(
        &self,
        account: AccountId,
        peer: &Mailbox,
        now: Timestamp,
    ) -> CoreResult<Conversation> {
        let mut state = self.lock();
        state.require_account(account)?;
        state.upsert_contact(peer);
        let key = ConversationKey::Direct {
            peer: peer.address.clone(),
        };
        let index =
            state.conversation_index(account, &key, Some(peer.display_name().to_owned()), now);
        let conversation = &mut state.conversations[index];
        conversation.update_title_from_peer(peer);
        Ok(conversation.clone())
    }

    async fn conversation(&self, id: ConversationId) -> CoreResult<Conversation> {
        self.lock().conversation(id).cloned()
    }

    async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        let state = self.lock();
        let mut rows: Vec<(Timestamp, ChatListItem)> = state
            .conversations
            .iter()
            .filter(|c| c.category == query.category && c.archived == query.archived)
            .filter(|c| query.account.is_none_or(|account| account == c.account_id))
            .filter(|c| !state.deleting.contains(&c.account_id))
            .map(|c| {
                let last = state.last_message(c.id);
                let item = ChatListItem {
                    conversation_id: c.id,
                    account_id: c.account_id,
                    title: c.title.clone(),
                    category: c.category,
                    last_message_at: c.last_message_at,
                    unread_count: c.unread_count,
                    preview: last.map(|message| preview_of(&message.body_text)),
                    last_direction: last.map(|message| message.direction),
                    last_status: last.map(|message| message.status),
                    archived: c.archived,
                    manual_category: c.category_source == CategorySource::Manual,
                };
                (c.last_message_at.unwrap_or(c.created_at), item)
            })
            .collect();
        rows.sort_by_key(|row| Reverse(row.0));
        Ok(rows
            .into_iter()
            .take(to_usize(query.limit))
            .map(|(_, item)| item)
            .collect())
    }

    async fn set_archived(&self, id: ConversationId, archived: bool) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.archived = archived;
        Ok(())
    }

    async fn set_category(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()> {
        self.lock()
            .conversation_mut(id)?
            .set_manual_category(category);
        Ok(())
    }

    async fn delete_empty_conversation(
        &self,
        id: ConversationId,
    ) -> CoreResult<Option<Vec<BlobId>>> {
        super::deletion::delete_empty_conversation(&mut self.lock(), id)
    }

    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        let mut state = self.lock();
        state.conversation_mut(id)?.unread_count = 0;
        let mut unread: Vec<&mut Message> = state
            .messages
            .iter_mut()
            .filter(|m| m.conversation_id == id && m.direction == Direction::Incoming && !m.seen)
            .collect();
        unread.sort_by_key(|message| message.date);
        let marked: Vec<MessageId> = unread
            .into_iter()
            .map(|message| {
                message.seen = true;
                message.id
            })
            .collect();
        let queued: Vec<(AccountId, MessageLocation)> = state
            .locations
            .iter()
            .filter(|(_, _, message)| marked.contains(message))
            .map(|(account, location, _)| (*account, location.clone()))
            .collect();
        for entry in queued {
            if !state.seen_pending.contains(&entry) {
                state.seen_pending.push(entry);
            }
        }
        Ok(marked)
    }
}
