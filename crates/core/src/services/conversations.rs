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

    /// Rows of a chat list.
    pub async fn chat_list(&self, query: &ChatListQuery) -> CoreResult<Vec<ChatListItem>> {
        self.store.chat_list(query).await
    }

    /// Messages of a conversation, oldest first; `limit` is clamped to
    /// `1..=MAX_PAGE`.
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

    /// Marks the conversation read; returns the messages to flag `\Seen` on
    /// the server.
    pub async fn mark_read(&self, id: ConversationId) -> CoreResult<Vec<MessageId>> {
        let account = self.store.conversation(id).await?.account_id;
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
    pub async fn archive(&self, id: ConversationId) -> CoreResult<()> {
        self.store.set_archived(id, true).await?;
        self.notify_list_changed(id).await
    }

    /// Brings an archived conversation back.
    pub async fn unarchive(&self, id: ConversationId) -> CoreResult<()> {
        self.store.set_archived(id, false).await?;
        self.notify_list_changed(id).await
    }

    /// Moves the conversation to `category` (`Some`) or back to the automatic
    /// category (`None`).
    pub async fn classify(&self, id: ConversationId, category: Option<Category>) -> CoreResult<()> {
        self.store.set_category(id, category).await?;
        self.notify_list_changed(id).await
    }

    async fn notify_list_changed(&self, id: ConversationId) -> CoreResult<()> {
        let account = self.store.conversation(id).await?.account_id;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Repo traits must be in scope to call their methods on a concrete store.
    use crate::ports::{AccountRepo, ConversationRepo, MessageRepo};
    use crate::testing::fixtures::{OWNER, account, batch, incoming};
    use crate::testing::{FixedClock, InMemoryStore};
    use crate::{CoreError, Timestamp};

    struct Setup {
        store: Arc<InMemoryStore>,
        service: ConversationService,
        receiver: crate::events::EventStream,
        account: crate::model::Account,
    }

    async fn setup() -> Setup {
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let events = EventBus::default();
        let receiver = events.subscribe();
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(77)));
        let service = ConversationService::new(store.clone(), clock, events);
        Setup {
            store,
            service,
            receiver,
            account,
        }
    }

    #[tokio::test]
    async fn start_chat_validates_the_address_and_notifies() {
        let mut s = setup().await;
        let error = s
            .service
            .start_chat(s.account.id, "not an address", None)
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Validation(_)));

        let id = s
            .service
            .start_chat(s.account.id, " Julia@Pulse.Example ", Some("Julia".into()))
            .await
            .unwrap();
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: s.account.id
            }
        );
        let chats = s
            .service
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap();
        assert_eq!(chats[0].conversation_id, id);
        assert_eq!(
            s.store.conversation(id).await.unwrap().created_at,
            Timestamp::from_millis(77)
        );
    }

    #[tokio::test]
    async fn mark_read_notifies_only_when_something_changed() {
        let mut s = setup().await;
        let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        let id = s
            .store
            .ingest(&batch(&s.account, vec![message], None))
            .await
            .unwrap()
            .conversations[0];

        assert_eq!(s.service.mark_read(id).await.unwrap().len(), 1);
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: s.account.id
            }
        );
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::MessagesChanged { conversation: id }
        );
        assert!(s.service.mark_read(id).await.unwrap().is_empty());
        assert!(s.receiver.try_recv().is_none());
    }

    #[tokio::test]
    async fn archive_classify_and_page() {
        let mut s = setup().await;
        let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        let id = s
            .store
            .ingest(&batch(&s.account, vec![message], None))
            .await
            .unwrap()
            .conversations[0];

        s.service.archive(id).await.unwrap();
        assert!(
            s.service
                .chat_list(&ChatListQuery::new(Category::Chat))
                .await
                .unwrap()
                .is_empty()
        );
        s.service.unarchive(id).await.unwrap();
        s.service
            .classify(id, Some(Category::OtherMail))
            .await
            .unwrap();
        assert_eq!(
            s.service
                .chat_list(&ChatListQuery::new(Category::OtherMail))
                .await
                .unwrap()
                .len(),
            1
        );
        for _ in 0..3 {
            assert_eq!(
                s.receiver.try_recv().unwrap(),
                CoreEvent::ConversationsChanged {
                    account: s.account.id
                }
            );
        }

        assert_eq!(
            s.service.messages_page(id, None, 0).await.unwrap().len(),
            1,
            "limit 0 is raised to 1"
        );
    }
}
