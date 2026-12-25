//! Reminders (ADR 0021): puts a chat away until later and brings it back.

use std::collections::HashSet;
use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::Reminder;
use crate::ports::{Clock, Store};
use crate::{ConversationId, CoreError, CoreResult, Timestamp};

/// Sets reminders and finds those that are due. New mail ends one without
/// this service: [`Conversation::record_message`](crate::model::Conversation::record_message).
pub struct ReminderService {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    events: EventBus,
}

impl ReminderService {
    /// Creates the service.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, clock: Arc<dyn Clock>, events: EventBus) -> Self {
        Self {
            store,
            clock,
            events,
        }
    }

    /// See [`Pulse::remind`](crate::facade::Pulse::remind).
    ///
    /// # Errors
    ///
    /// As the facade method says.
    pub async fn remind(&self, id: ConversationId, at: Timestamp) -> CoreResult<()> {
        let account = self.store.conversation(id).await?.account_id;
        let set_at = self.clock.now();
        if at <= set_at {
            return Err(CoreError::Validation(
                "a reminder needs a later time".into(),
            ));
        }
        self.store
            .set_reminder(id, Reminder::new(at, set_at))
            .await?;
        self.events
            .publish(CoreEvent::ConversationsChanged { account });
        Ok(())
    }

    /// Brings back every chat whose time has come and returns them, the
    /// longest due first. The caller tells the user.
    ///
    /// # Errors
    ///
    /// The store's.
    pub async fn bring_back_due(&self) -> CoreResult<Vec<ConversationId>> {
        let back = self.store.bring_back_due(self.clock.now()).await?;
        let accounts: HashSet<_> = back.iter().map(|chat| chat.account_id).collect();
        for account in accounts {
            self.events
                .publish(CoreEvent::ConversationsChanged { account });
        }
        Ok(back.into_iter().map(|chat| chat.id).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;
    use crate::ports::{AccountRepo, ConversationRepo};
    use crate::testing::fixtures::{account, mailbox};
    use crate::testing::{FixedClock, InMemoryStore};
    use crate::views::ChatListQuery;

    #[tokio::test]
    async fn a_chat_goes_away_and_comes_back_in_time() {
        let store = Arc::new(InMemoryStore::new());
        let owner = account();
        store.insert_account(&owner).await.unwrap();
        let anna = mailbox("anna@pulse.example", None);
        let start = Timestamp::from_millis(1_000);
        let chat = store.open_direct(owner.id, &anna, start).await.unwrap().id;
        let clock = Arc::new(FixedClock::new(start));
        let events = EventBus::default();
        let mut changes = events.subscribe();
        let service = ReminderService::new(store.clone(), clock.clone(), events);

        for past in [500, 1_000] {
            let outcome = service.remind(chat, Timestamp::from_millis(past)).await;
            assert!(matches!(outcome, Err(CoreError::Validation(_))), "{past}");
        }
        let missing = service.remind(ConversationId::new(), start).await;
        assert!(matches!(missing, Err(CoreError::NotFound(_))));
        assert!(changes.try_recv().is_none(), "nothing changed yet");

        let at = Timestamp::from_millis(5_000);
        service.remind(chat, at).await.unwrap();
        let account = owner.id;
        let changed = CoreEvent::ConversationsChanged { account };
        assert_eq!(changes.try_recv().unwrap(), changed);
        let main = ChatListQuery::new(Category::Chat);
        assert!(store.chat_list(&main).await.unwrap().is_empty());

        clock.set(Timestamp::from_millis(4_999));
        assert_eq!(service.bring_back_due().await.unwrap(), []);
        assert!(changes.try_recv().is_none());
        clock.set(at);
        assert_eq!(service.bring_back_due().await.unwrap(), [chat]);
        assert_eq!(changes.try_recv().unwrap(), changed);
        let rows = store.chat_list(&main).await.unwrap();
        assert_eq!(rows[0].remind_at, Some(at));
        assert_eq!(service.bring_back_due().await.unwrap(), [], "only once");
    }
}
