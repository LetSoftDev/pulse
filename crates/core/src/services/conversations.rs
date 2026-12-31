//! Chat list and conversation use cases (P09–P11).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{Category, CategorySource, Message};
use crate::ports::{Clock, Store};
use crate::rules::joined_to;
use crate::views::{ChatListItem, ChatListQuery, preview_of};
use crate::{AccountId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, MessageId};

/// What the chat list and conversation screens call.
pub struct ConversationService {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    events: EventBus,
}

impl ConversationService {
    /// Largest page of messages returned at once.
    pub const MAX_PAGE: u32 = 200;

    /// Creates the service.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, clock: Arc<dyn Clock>, events: EventBus) -> Self {
        Self {
            store,
            clock,
            events,
        }
    }

    /// Opens (or creates) the chat with `address` — "New chat" (P11).
    /// `Validation` for a malformed address.
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn start_chat(
        &self,
        account: AccountId,
        address: &str,
        name: Option<String>,
    ) -> CoreResult<ConversationId> {
        let address = EmailAddress::parse(address)?;
        let address = self.store.account(account).await?.chat_with(address);
        let peer = Mailbox::new(address, name);
        let conversation = self
            .store
            .open_direct(account, &peer, self.clock.now())
            .await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(conversation.id)
    }

    /// Rows of a chat list; `query.limit` is capped at
    /// [`ChatListQuery::MAX_LIMIT`].
    pub async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        let query = ChatListQuery {
            limit: query.limit.min(ChatListQuery::MAX_LIMIT),
            ..query.clone()
        };
        self.store.chat_list(&query).await
    }

    /// The chat-list row of one conversation, as [`Self::chat_list`]
    /// fills it: for the conversation header and for search hits, which
    /// carry only ids. `NotFound` if it is missing, or its account is being
    /// removed (the chat lists already leave those out).
    pub async fn chat(&self, id: ConversationId) -> CoreResult<ChatListItem> {
        let conversation = self.store.conversation(id).await?;
        if self
            .store
            .accounts_being_deleted()
            .await?
            .contains(&conversation.account_id)
        {
            return Err(CoreError::NotFound("the conversation".into()));
        }
        let newest = self.store.messages_page(id, None, 1).await?.pop();
        let blocked = self.store.blocked_senders().await?;
        let peer = conversation.key.peer().cloned();
        let joined = self.store.joined_addresses().await?;
        Ok(ChatListItem {
            conversation_id: conversation.id,
            account_id: conversation.account_id,
            title: conversation.title,
            joined: peer
                .as_ref()
                .map_or_else(Vec::new, |peer| joined_to(&joined, peer)),
            blocked: peer.as_ref().is_some_and(|peer| blocked.contains(peer)),
            peer,
            category: conversation.category,
            last_message_at: conversation.last_message_at,
            unread_count: conversation.unread_count,
            preview: newest
                .as_ref()
                .map(|message| preview_of(&message.body_text)),
            last_direction: newest.as_ref().map(|message| message.direction),
            last_status: newest.as_ref().map(|message| message.status),
            last_encryption: newest.as_ref().and_then(|message| message.encryption),
            archived: conversation.archived,
            pinned: conversation.pinned,
            muted: conversation.muted,
            remind_at: conversation.reminder.map(|reminder| reminder.at),
            manual_category: conversation.category_source == CategorySource::Manual,
        })
    }

    /// Messages of a conversation, oldest first; `limit` is clamped to
    /// `1..=MAX_PAGE`. An unknown conversation or `before` gives an empty
    /// page, not `NotFound`.
    pub async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<Message>> {
        self.store
            .messages_page(conversation, before, limit.clamp(1, Self::MAX_PAGE))
            .await
    }

    /// Marks the conversation read (the store queues `\Seen` for the
    /// server); returns the messages it marked.
    pub async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        let account = self.account_of(id).await?;
        let marked = self.store.mark_read(id).await?;
        if !marked.is_empty() {
            self.events
                .publish(CoreEvent::ConversationsChanged { account });
            self.events
                .publish(CoreEvent::MessagesChanged { conversation: id });
        }
        Ok(marked)
    }

    /// Marks the newest incoming message unread (the store queues the mark
    /// for the server); returns it, or `None` if it was unread already or
    /// there is no incoming message.
    pub async fn mark_unread(&self, id: ConversationId) -> CoreResult<Option<MessageId>> {
        let account = self.account_of(id).await?;
        let marked = self.store.mark_unread(id).await?;
        if marked.is_some() {
            self.events
                .publish(CoreEvent::ConversationsChanged { account });
            self.events
                .publish(CoreEvent::MessagesChanged { conversation: id });
        }
        Ok(marked)
    }

    /// Hides the conversation from the main list (local only).
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn archive(&self, id: ConversationId) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_archived(id, true).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Brings an archived conversation back, and ends its reminder.
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn unarchive(&self, id: ConversationId) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_archived(id, false).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Lists the conversation before the others of its category, or no
    /// longer. Pinning brings it back from the archive.
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn set_pinned(&self, id: ConversationId, pinned: bool) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_pinned(id, pinned).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Stops the notices about its new mail, or shows them again.
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn set_muted(&self, id: ConversationId, muted: bool) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_muted(id, muted).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Moves the conversation to `category` (`Some`) or back to the automatic
    /// category (`None`).
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn classify(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_category(id, category).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Looks the account up before any change, so an unknown id fails with
    /// `NotFound` without side effects.
    async fn account_of(&self, id: ConversationId) -> CoreResult<AccountId> {
        Ok(self.store.conversation(id).await?.account_id)
    }
}

#[cfg(test)]
#[path = "conversations_tests.rs"]
mod tests;
