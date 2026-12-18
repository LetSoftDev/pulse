//! Chat list and conversation use cases (P09–P11).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{Category, Message};
use crate::ports::{Clock, Store};
use crate::views::{ChatListItem, ChatListQuery};
use crate::{AccountId, ConversationId, CoreResult, EmailAddress, Mailbox, MessageId};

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
        let peer = Mailbox::new(EmailAddress::parse(address)?, name);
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

    /// Hides the conversation from the main list (local only).
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn archive(&self, id: ConversationId) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_archived(id, true).await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Brings an archived conversation back.
    /// Publishes `ConversationsChanged` even if nothing changed.
    pub async fn unarchive(&self, id: ConversationId) -> CoreResult<()> {
        let account = self.account_of(id).await?;
        self.store.set_archived(id, false).await?;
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
