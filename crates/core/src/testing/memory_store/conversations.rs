//! [`ConversationRepo`] of the in-memory store.

use std::cmp::Reverse;

use async_trait::async_trait;

use super::InMemoryStore;
use super::state::{State, to_usize};
use crate::model::{Category, CategorySource, Conversation, ConversationKey, Lock, Reminder};
use crate::ports::ConversationRepo;
use crate::rules::joined_to;
use crate::views::{ChatListItem, ChatListQuery, LastReaction, preview_of};
use crate::{AccountId, BlobId, ConversationId, CoreError, CoreResult, Mailbox, Timestamp};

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

    async fn direct_conversations(&self) -> CoreResult<Vec<Conversation>> {
        let state = self.lock();
        Ok(state
            .conversations
            .iter()
            .filter(|c| c.key.peer().is_some() && !state.deleting.contains(&c.account_id))
            .cloned()
            .collect())
    }

    async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        let state = self.lock();
        let mut rows: Vec<((bool, Timestamp), ChatListItem)> = state
            .conversations
            .iter()
            .filter(|c| c.category == query.category && c.archived == query.archived)
            .filter(|c| query.account.is_none_or(|account| account == c.account_id))
            .filter(|c| !state.deleting.contains(&c.account_id))
            .map(|c| {
                let item = row(&state, c);
                let activity = c.last_message_at.unwrap_or(c.created_at);
                let reminded = c.reminder.map_or(activity, |reminder| reminder.listed_at());
                ((c.pinned, activity.max(reminded)), item)
            })
            .collect();
        rows.sort_by_key(|row| Reverse(row.0));
        Ok(rows
            .into_iter()
            .take(to_usize(query.limit))
            .map(|(_, item)| item)
            .collect())
    }

    async fn chat_row(&self, id: ConversationId) -> CoreResult<ChatListItem> {
        let state = self.lock();
        let conversation = state.conversation(id)?;
        if state.deleting.contains(&conversation.account_id) {
            return Err(CoreError::NotFound("conversation".into()));
        }
        Ok(row(&state, conversation))
    }

    async fn unread_in_chats(&self) -> CoreResult<u32> {
        let state = self.lock();
        let silent = |chat: ConversationId| {
            let messages = state.messages.iter().filter(|m| m.conversation_id == chat);
            let unread = messages.filter(|m| m.is_unread());
            let silent = unread.filter(|m| state.blocked.contains(&m.from.address));
            u32::try_from(silent.count()).unwrap_or(u32::MAX)
        };
        Ok(state
            .conversations
            .iter()
            .filter(|c| c.category == Category::Chat && !c.archived && !c.muted)
            .filter(|c| !state.deleting.contains(&c.account_id))
            .map(|c| c.unread_count.saturating_sub(silent(c.id)))
            .sum())
    }

    async fn set_archived(&self, id: ConversationId, archived: bool) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.set_archived(archived);
        Ok(())
    }

    async fn set_pinned(&self, id: ConversationId, pinned: bool) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.set_pinned(pinned);
        Ok(())
    }

    async fn set_muted(&self, id: ConversationId, muted: bool) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.muted = muted;
        Ok(())
    }

    async fn set_lock(&self, id: ConversationId, lock: Lock) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.lock = Some(lock);
        Ok(())
    }

    async fn lock_of(&self, account: AccountId, key: &ConversationKey) -> CoreResult<Option<Lock>> {
        let state = self.lock();
        let key = &state.person_key(key);
        let mut chats = state.conversations.iter();
        if let Some(chat) = chats.find(|c| c.account_id == account && c.key == *key) {
            return Ok(chat.lock);
        }
        let mut waiting = state.pending_choices.iter();
        let choice = waiting.find(|c| c.account_id == account && c.key == *key);
        Ok(choice.and_then(|choice| choice.lock))
    }

    async fn set_reminder(&self, id: ConversationId, reminder: Reminder) -> CoreResult<()> {
        self.lock().conversation_mut(id)?.set_reminder(reminder);
        Ok(())
    }

    async fn bring_back_due(&self, now: Timestamp) -> CoreResult<Vec<Conversation>> {
        let mut state = self.lock();
        let deleting = state.deleting.clone();
        let mut due: Vec<(Timestamp, &mut Conversation)> = state
            .conversations
            .iter_mut()
            .filter(|c| c.archived && !deleting.contains(&c.account_id))
            .filter_map(|c| Some((c.reminder?.at, c)))
            .filter(|(at, _)| *at <= now)
            .collect();
        due.sort_by_key(|(at, _)| *at);
        Ok(due
            .into_iter()
            .map(|(_, chat)| {
                chat.bring_back(now);
                chat.clone()
            })
            .collect())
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
}

/// What the chat list shows of the conversation `c`.
fn row(state: &State, c: &Conversation) -> ChatListItem {
    let last = state.last_message(c.id, false);
    let reaction = state.last_message(c.id, true);
    let on = reaction.and_then(|reaction| state.target_of(reaction));
    let peer = c.key.peer();
    ChatListItem {
        conversation_id: c.id,
        account_id: c.account_id,
        title: c.title.clone(),
        peer: peer.cloned(),
        joined: peer.map_or_else(Vec::new, |peer| joined_to(&state.joined, peer)),
        blocked: peer.is_some_and(|peer| state.blocked.contains(peer)),
        namesake: None,
        category: c.category,
        last_message_at: c.last_message_at,
        unread_count: c.unread_count,
        preview: last.map(|message| preview_of(&message.body_text)),
        last_direction: last.map(|message| message.direction),
        last_status: last.map(|message| message.status),
        last_encryption: last.and_then(|message| message.encryption),
        last_written_at: last.map(|message| message.date),
        last_reaction: reaction.zip(on).map(|(reaction, on)| LastReaction {
            emoji: reaction.body_text.clone(),
            on: preview_of(&on.body_text),
            direction: reaction.direction,
            status: reaction.status,
        }),
        archived: c.archived,
        pinned: c.pinned,
        muted: c.muted,
        remind_at: c.reminder.map(|reminder| reminder.at),
        manual_category: c.category_source == CategorySource::Manual,
    }
}
