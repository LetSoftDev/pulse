//! Files messages from the mail transport into conversations (spec §3.1, §4).

use std::sync::Arc;

use crate::events::{CoreEvent, EventBus};
use crate::model::{
    Account, FiledMessage, FolderCursor, IncomingMessage, IngestBatch, IngestOutcome,
    UnreadableMessage,
};
use crate::ports::{Clock, Store};
use crate::{CoreError, CoreResult};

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
    ///
    /// Pass the current account: its address decides which participant is
    /// the owner. A batch comes from one folder: `Validation` if the
    /// messages' locations and the cursor name different folders, or if the
    /// cursor belongs to another account. Messages without a location
    /// (local outgoing mail) may join any batch.
    pub async fn ingest(
        &self,
        account: &Account,
        messages: Vec<IncomingMessage>,
        cursor: Option<FolderCursor>,
    ) -> CoreResult<IngestOutcome> {
        self.ingest_folder(account, messages, Vec::new(), cursor)
            .await
    }

    /// Like [`Self::ingest`], also recording the messages of the same
    /// folder that could not be read, in the same transaction as the
    /// cursor that moves past them (spec §4).
    pub async fn ingest_folder(
        &self,
        account: &Account,
        messages: Vec<IncomingMessage>,
        unreadable: Vec<UnreadableMessage>,
        cursor: Option<FolderCursor>,
    ) -> CoreResult<IngestOutcome> {
        check_one_folder(account, &messages, &unreadable, cursor.as_ref())?;
        let own = account.own_addresses();
        let batch = IngestBatch {
            account_id: account.id,
            unreadable,
            messages: messages
                .into_iter()
                .map(|message| FiledMessage::new(&own, message))
                .collect(),
            cursor,
            received_at: self.clock.now(),
        };
        let outcome = self.store.ingest(&batch).await?;
        if !outcome.inserted.is_empty() || !outcome.remarked.is_empty() {
            self.events.publish(CoreEvent::ConversationsChanged {
                account: account.id,
            });
            for conversation in outcome.conversations.iter().chain(&outcome.remarked) {
                self.events.publish(CoreEvent::MessagesChanged {
                    conversation: *conversation,
                });
            }
        }
        Ok(outcome)
    }
}

/// A batch carries one cursor, so its messages must come from that cursor's
/// folder and account; otherwise the cursor would claim progress in a
/// folder that was not synced.
fn check_one_folder(
    account: &Account,
    messages: &[IncomingMessage],
    unreadable: &[UnreadableMessage],
    cursor: Option<&FolderCursor>,
) -> CoreResult<()> {
    if cursor.is_some_and(|cursor| cursor.account_id != account.id) {
        return Err(CoreError::Validation(
            "the folder cursor belongs to another account".into(),
        ));
    }
    let mut folders = messages
        .iter()
        .filter_map(|message| message.location.as_ref())
        .chain(unreadable.iter().map(|unreadable| &unreadable.location))
        .map(|location| location.folder.as_str())
        .chain(cursor.map(|cursor| cursor.folder.as_str()));
    if let Some(first) = folders.next()
        && folders.any(|folder| folder != first)
    {
        // No folder names in the message: they are user content.
        return Err(CoreError::Validation(
            "an ingest batch must come from one folder".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // Repo traits must be in scope to call their methods on a concrete store.
    use crate::model::{Category, MessageLocation};
    use crate::ports::{AccountRepo, ConversationRepo, SyncStateRepo};
    use crate::testing::fixtures::{OWNER, account, incoming};
    use crate::testing::{FixedClock, InMemoryStore};
    use crate::views::ChatListQuery;
    use crate::{AccountId, Timestamp};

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

    #[tokio::test]
    async fn two_conversations_in_one_batch_notify_the_list_once() {
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let events = EventBus::default();
        let mut receiver = events.subscribe();
        let service = IngestService::new(
            store,
            Arc::new(FixedClock::new(Timestamp::from_millis(50))),
            events,
        );

        let messages = vec![
            incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000),
            incoming("b1@pulse.example", "boris@pulse.example", &[OWNER], 2_000),
        ];
        let outcome = service.ingest(&account, messages, None).await.unwrap();
        assert_eq!(outcome.conversations.len(), 2);
        assert_eq!(
            receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: account.id
            }
        );
        for conversation in outcome.conversations {
            assert_eq!(
                receiver.try_recv().unwrap(),
                CoreEvent::MessagesChanged { conversation }
            );
        }
        assert!(receiver.try_recv().is_none());
    }

    fn located(message_id: &str, folder: &str) -> IncomingMessage {
        let mut message = incoming(message_id, "anna@pulse.example", &[OWNER], 1_000);
        message.location = Some(MessageLocation {
            folder: folder.into(),
            uidvalidity: 7,
            uid: 1,
        });
        message
    }

    /// Runs `ingest` on a fresh store and checks that it is refused as
    /// invalid with nothing stored and nothing published. `cursor` gets the
    /// id of the store's account.
    async fn assert_rejected(
        messages: Vec<IncomingMessage>,
        cursor: impl FnOnce(AccountId) -> FolderCursor,
    ) {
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
        let result = service
            .ingest(&account, messages, Some(cursor(account.id)))
            .await;
        assert!(
            matches!(result, Err(CoreError::Validation(_))),
            "{result:?}"
        );
        assert!(
            store
                .chat_list(&ChatListQuery::new(Category::Chat))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.cursor(account.id, "INBOX").await.unwrap(), None);
        assert!(receiver.try_recv().is_none());
    }

    #[tokio::test]
    async fn a_batch_from_two_folders_is_rejected() {
        assert_rejected(
            vec![
                located("a@pulse.example", "INBOX"),
                located("b@pulse.example", "Archive"),
            ],
            |account| FolderCursor::new(account, "INBOX", 7, 12),
        )
        .await;
    }

    #[tokio::test]
    async fn a_cursor_for_another_folder_than_the_messages_is_rejected() {
        assert_rejected(vec![located("a@pulse.example", "INBOX")], |account| {
            FolderCursor::new(account, "Archive", 7, 12)
        })
        .await;
    }

    #[tokio::test]
    async fn a_cursor_of_another_account_is_rejected() {
        assert_rejected(vec![located("a@pulse.example", "INBOX")], |_| {
            FolderCursor::new(AccountId::new(), "INBOX", 7, 12)
        })
        .await;
    }

    #[tokio::test]
    async fn local_messages_without_a_location_go_with_any_folder() {
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let service = IngestService::new(
            store,
            Arc::new(FixedClock::new(Timestamp::from_millis(50))),
            EventBus::default(),
        );
        let local = incoming("l@pulse.example", OWNER, &["anna@pulse.example"], 2_000);
        let cursor = FolderCursor::new(account.id, "INBOX", 7, 12);
        let outcome = service
            .ingest(
                &account,
                vec![located("a@pulse.example", "INBOX"), local],
                Some(cursor),
            )
            .await
            .unwrap();
        assert_eq!(outcome.inserted.len(), 2);
    }

    /// A known message found read at a second place becomes read, and the
    /// open conversation is told.
    #[tokio::test]
    async fn a_read_state_taken_over_is_published() {
        let store = Arc::new(InMemoryStore::new());
        let account = account();
        store.insert_account(&account).await.unwrap();
        let events = EventBus::default();
        let mut receiver = events.subscribe();
        let clock = Arc::new(FixedClock::new(Timestamp::from_millis(50)));
        let service = IngestService::new(store.clone(), clock, events);
        let copy = |uid, seen| {
            let mut message = incoming("m@pulse.example", "anna@pulse.example", &[OWNER], 1);
            message.seen = seen;
            message.location = Some(MessageLocation {
                folder: "INBOX".into(),
                uidvalidity: 7,
                uid,
            });
            vec![message]
        };
        let first = service.ingest(&account, copy(1, false), None).await;
        let conversation = first.unwrap().conversations[0];
        while receiver.try_recv().is_some() {}

        let outcome = service.ingest(&account, copy(2, true), None).await.unwrap();

        assert_eq!(outcome.remarked, [conversation]);
        let account = account.id;
        assert_eq!(
            receiver.try_recv(),
            Some(CoreEvent::ConversationsChanged { account })
        );
        assert_eq!(
            receiver.try_recv(),
            Some(CoreEvent::MessagesChanged { conversation })
        );
    }

    #[tokio::test]
    async fn cursor_only_batch_saves_the_cursor_and_publishes_nothing() {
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

        let cursor = FolderCursor::new(account.id, "INBOX", 7, 12);
        let outcome = service
            .ingest(&account, Vec::new(), Some(cursor.clone()))
            .await
            .unwrap();
        assert!(outcome.inserted.is_empty());
        assert_eq!(
            store.cursor(account.id, "INBOX").await.unwrap(),
            Some(cursor)
        );
        assert!(receiver.try_recv().is_none());
    }
}
