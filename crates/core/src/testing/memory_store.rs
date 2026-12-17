//! An in-memory [`Store`](crate::ports::Store). It must behave exactly like
//! `pulse-storage`; the contract suite checks both.

use std::sync::{Mutex, MutexGuard};

use async_trait::async_trait;

use crate::model::{
    Account, Category, Contact, Conversation, ConversationKey, Direction, FolderCursor,
    IngestBatch, IngestOutcome, Message, MessageLocation,
};
use crate::ports::{AccountRepo, ContactRepo, ConversationRepo, MessageRepo, SyncStateRepo};
use crate::rules::conversation_title;
use crate::views::{ChatListItem, ChatListQuery, preview_of};
use crate::{
    AccountId, ContactId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, MessageId,
    Timestamp,
};

#[derive(Default)]
struct State {
    accounts: Vec<Account>,
    contacts: Vec<Contact>,
    conversations: Vec<Conversation>,
    /// Insertion order is the storage order used to break date ties.
    messages: Vec<Message>,
    locations: Vec<(AccountId, MessageLocation, MessageId)>,
    cursors: Vec<FolderCursor>,
}

impl State {
    fn require_account(&self, id: AccountId) -> CoreResult<()> {
        if self.accounts.iter().any(|account| account.id == id) {
            Ok(())
        } else {
            Err(CoreError::NotFound("account".into()))
        }
    }

    fn conversation(&self, id: ConversationId) -> CoreResult<&Conversation> {
        self.conversations
            .iter()
            .find(|conversation| conversation.id == id)
            .ok_or_else(|| CoreError::NotFound("conversation".into()))
    }

    fn conversation_mut(&mut self, id: ConversationId) -> CoreResult<&mut Conversation> {
        self.conversations
            .iter_mut()
            .find(|conversation| conversation.id == id)
            .ok_or_else(|| CoreError::NotFound("conversation".into()))
    }

    fn upsert_contact(&mut self, peer: &Mailbox) {
        if let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|contact| contact.address == peer.address)
        {
            if peer.name.is_some() {
                contact.name.clone_from(&peer.name);
            }
        } else {
            self.contacts.push(Contact {
                id: ContactId::new(),
                address: peer.address.clone(),
                name: peer.name.clone(),
            });
        }
    }

    /// Index of the conversation with `key`, created if missing.
    fn conversation_index(
        &mut self,
        account: AccountId,
        key: &ConversationKey,
        title: Option<String>,
        now: Timestamp,
    ) -> usize {
        if let Some(index) = self
            .conversations
            .iter()
            .position(|conversation| conversation.account_id == account && conversation.key == *key)
        {
            return index;
        }
        self.conversations
            .push(Conversation::new(account, key.clone(), title, now));
        self.conversations.len() - 1
    }

    fn last_message(&self, conversation: ConversationId) -> Option<&Message> {
        // `max_by_key` returns the last of equal maxima: newest date, then
        // latest stored, like `ORDER BY date DESC, seq DESC`.
        self.messages
            .iter()
            .filter(|message| message.conversation_id == conversation)
            .max_by_key(|message| message.date)
    }

    fn prune_contacts(&mut self) {
        let peers: Vec<EmailAddress> = self
            .conversations
            .iter()
            .filter_map(|conversation| match &conversation.key {
                ConversationKey::Direct { peer } => Some(peer.clone()),
                ConversationKey::Thread { .. } => None,
            })
            .collect();
        self.contacts
            .retain(|contact| peers.contains(&contact.address));
    }
}

/// Every store port, in memory. For tests only.
#[derive(Default)]
pub struct InMemoryStore {
    state: Mutex<State>,
}

impl InMemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn to_usize(limit: u32) -> usize {
    usize::try_from(limit).unwrap_or(usize::MAX)
}

#[async_trait]
impl AccountRepo for InMemoryStore {
    async fn insert_account(&self, account: &Account) -> CoreResult<()> {
        let mut state = self.lock();
        if state
            .accounts
            .iter()
            .any(|existing| existing.address == account.address)
        {
            return Err(CoreError::Validation(
                "an account with this address already exists".into(),
            ));
        }
        state.accounts.push(account.clone());
        Ok(())
    }

    async fn account(&self, id: AccountId) -> CoreResult<Account> {
        self.lock()
            .accounts
            .iter()
            .find(|account| account.id == id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("account".into()))
    }

    async fn accounts(&self) -> CoreResult<Vec<Account>> {
        let mut accounts = self.lock().accounts.clone();
        accounts.sort_by_key(|account| account.created_at);
        Ok(accounts)
    }

    async fn delete_account(&self, id: AccountId) -> CoreResult<()> {
        let mut state = self.lock();
        state.require_account(id)?;
        state.accounts.retain(|account| account.id != id);
        state
            .conversations
            .retain(|conversation| conversation.account_id != id);
        state.messages.retain(|message| message.account_id != id);
        state.locations.retain(|(account, _, _)| *account != id);
        state.cursors.retain(|cursor| cursor.account_id != id);
        state.prune_contacts();
        Ok(())
    }
}

#[async_trait]
impl ContactRepo for InMemoryStore {
    async fn contacts(&self, query: &str, limit: u32) -> CoreResult<Vec<Contact>> {
        let mut contacts: Vec<Contact> = self
            .lock()
            .contacts
            .iter()
            .filter(|contact| contact.matches(query))
            .cloned()
            .collect();
        contacts.sort_by_key(Contact::sort_key);
        contacts.truncate(to_usize(limit));
        Ok(contacts)
    }
}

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
                };
                (c.last_message_at.unwrap_or(c.created_at), item)
            })
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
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

    async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        let mut state = self.lock();
        state.conversation_mut(id)?.unread_count = 0;
        let mut unread: Vec<&mut Message> = state
            .messages
            .iter_mut()
            .filter(|m| m.conversation_id == id && m.direction == Direction::Incoming && !m.seen)
            .collect();
        unread.sort_by_key(|message| message.date);
        Ok(unread
            .into_iter()
            .map(|message| {
                message.seen = true;
                message.id
            })
            .collect())
    }
}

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
        page.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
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
}

#[async_trait]
impl SyncStateRepo for InMemoryStore {
    async fn cursor(&self, account: AccountId, folder: &str) -> CoreResult<Option<FolderCursor>> {
        Ok(self
            .lock()
            .cursors
            .iter()
            .find(|c| c.account_id == account && c.folder == folder)
            .cloned())
    }

    async fn reset_folder(&self, account: AccountId, folder: &str) -> CoreResult<()> {
        let mut state = self.lock();
        state
            .cursors
            .retain(|c| !(c.account_id == account && c.folder == folder));
        state
            .locations
            .retain(|(a, location, _)| !(*a == account && location.folder == folder));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::store_contract_tests!(std::sync::Arc::new(InMemoryStore::new()));
}
