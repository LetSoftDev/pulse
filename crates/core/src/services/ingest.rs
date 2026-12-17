//! Files messages from the mail transport into conversations (spec §3.1, §4).

use std::sync::Arc;

use crate::CoreResult;
use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Account, FiledMessage, FolderCursor, IncomingMessage, IngestBatch, IngestOutcome,
};
use crate::ports::{Clock, Store};

/// Turns parsed messages into conversation messages.
pub struct IngestService {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    events: EventBus,
}

impl IngestService {
    /// Creates the service.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, clock: Arc<dyn Clock>, events: EventBus) -> Self {
        Self {
            store,
            clock,
            events,
        }
    }

    /// Files `messages` for `account` and stores them together with `cursor`
    /// in one transaction, then tells the UI what changed.
    pub async fn ingest(
        &self,
        account: &Account,
        messages: Vec<IncomingMessage>,
        cursor: Option<FolderCursor>,
    ) -> CoreResult<IngestOutcome> {
        let batch = IngestBatch {
            account_id: account.id,
            messages: messages
                .into_iter()
                .map(|message| FiledMessage::new(&account.address, message))
                .collect(),
            cursor,
            received_at: self.clock.now(),
        };
        let outcome = self.store.ingest(&batch).await?;
        if !outcome.inserted.is_empty() {
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
            for conversation in &outcome.conversations {
                self.events.publish(CoreEvent::MessagesChanged {
                    conversation: *conversation,
                });
            }
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Repo traits must be in scope to call their methods on a concrete store.
    use crate::Timestamp;
    use crate::ports::{AccountRepo, ConversationRepo};
    use crate::testing::fixtures::{OWNER, account, incoming};
    use crate::testing::{FixedClock, InMemoryStore};

    #[tokio::test]
    async fn ingest_stores_and_notifies_once_per_change() {
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let events = EventBus::default();
        let mut receiver = events.subscribe();
        let service = IngestService::new(
            store.clone(),
            Arc::new(FixedClock::new(Timestamp::from_millis(50))),
            events,
        );

        let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
        let outcome = service
            .ingest(&account, vec![message.clone()], None)
            .await
            .unwrap();
        assert_eq!(outcome.inserted.len(), 1);
        assert_eq!(
            receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: account.id
            }
        );
        assert_eq!(
            receiver.try_recv().unwrap(),
            CoreEvent::MessagesChanged {
                conversation: outcome.conversations[0]
            }
        );
        let conversation = store.conversation(outcome.conversations[0]).await.unwrap();
        assert_eq!(
            conversation.created_at,
            Timestamp::from_millis(50),
            "uses the clock"
        );

        let again = service.ingest(&account, vec![message], None).await.unwrap();
        assert_eq!(again.duplicates, 1);
        assert!(receiver.try_recv().is_none(), "duplicates change nothing");
    }
}
