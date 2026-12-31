//! Chat list and conversation use cases (P09–P11).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::Category;
use crate::ports::{Clock, Store};
use crate::services::{AddressBookService, fill_namesakes, message_views};
use crate::views::{ChatListItem, ChatListQuery, MessageView};
use crate::{AccountId, ConversationId, CoreError, CoreResult, EmailAddress, Mailbox, MessageId};

/// What the chat list and conversation screens call.
pub struct ConversationService {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    events: EventBus,
    address_book: Arc<AddressBookService>,
}

impl ConversationService {
    /// Largest page of messages returned at once.
    pub const MAX_PAGE: u32 = 200;

    /// Creates the service; `address_book` knows some of the people.
    #[must_use]
    pub fn new(
        store: Arc<dyn Store>,
        clock: Arc<dyn Clock>,
        events: EventBus,
        address_book: Arc<AddressBookService>,
    ) -> Self {
        Self {
            store,
            clock,
            events,
            address_book,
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
        let mut chats = self.store.chat_list(&query).await?;
        fill_namesakes(&*self.store, &self.address_book.book(), &mut chats).await?;
        Ok(chats)
    }

    /// The chat-list row of one conversation, as [`Self::chat_list`]
    /// fills it: for the conversation header. `NotFound` if it is missing, or
    /// its account is being removed (the chat lists already leave those out).
    pub async fn chat(&self, id: ConversationId) -> CoreResult<ChatListItem> {
        let chat = self.chats(&[id]).await?.pop();
        chat.ok_or_else(|| CoreError::NotFound("conversation".into()))
    }

    /// The rows of the conversations `ids`, in this order, without those that
    /// are gone or whose account is being removed.
    pub async fn chats(&self, ids: &[ConversationId]) -> CoreResult<Vec<ChatListItem>> {
        let mut chats = Vec::with_capacity(ids.len());
        for id in ids {
            match self.store.chat_row(*id).await {
                Ok(chat) => chats.push(chat),
                Err(CoreError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        fill_namesakes(&*self.store, &self.address_book.book(), &mut chats).await?;
        Ok(chats)
    }

    /// See [`Pulse::confirm_sender`](crate::facade::Pulse::confirm_sender).
    pub async fn confirm_sender(&self, address: &EmailAddress) -> CoreResult<()> {
        self.store.confirm_sender(address).await?;
        for account in self.store.accounts().await? {
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
        }
        Ok(())
    }

    /// Messages of a conversation, oldest first; `limit` is clamped to
    /// `1..=MAX_PAGE`. An unknown conversation or `before` gives an empty
    /// page, not `NotFound`.
    pub async fn messages_page(
        &self,
        conversation: ConversationId,
        before: Option<MessageId>,
        limit: u32,
    ) -> CoreResult<Vec<MessageView>> {
        let limit = limit.clamp(1, Self::MAX_PAGE);
        let page = self.store.messages_page(conversation, before, limit);
        message_views(self.store.as_ref(), page.await?).await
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

    /// Puts a star on the message, or takes it off (the store queues that for
    /// the server); returns whether that changed anything.
    pub async fn set_starred(&self, id: MessageId, starred: bool) -> CoreResult<bool> {
        let account = self.store.message(id).await?.account_id;
        let changed = self.store.set_starred(id, starred).await?;
        if let Some(conversation) = changed {
            // The list may show the starred messages.
            self.events
                .publish(CoreEvent::ConversationsChanged { account });
            self.events
                .publish(CoreEvent::MessagesChanged { conversation });
        }
        Ok(changed.is_some())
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
