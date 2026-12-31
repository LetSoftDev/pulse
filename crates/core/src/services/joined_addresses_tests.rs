//! Tests of [`JoinService`](super::JoinService). What happens to the mail is
//! in the store contract.

use super::*;
use crate::ports::{AccountRepo, JoinedAddressRepo, MessageRepo};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming};
use crate::testing::{InMemoryStore, RecordingNotifier};

const WORK: &str = "anna@work.example";
const HOME: &str = "anna@home.example";

#[tokio::test]
async fn the_open_chat_the_lists_and_the_notices_hear_of_it() {
    let store = Arc::new(InMemoryStore::new());
    let account = account();
    store.insert_account(&account).await.unwrap();
    let mail = vec![
        incoming("w@work.example", WORK, &[OWNER], 1_000),
        incoming("h@home.example", HOME, &[OWNER], 2_000),
    ];
    let chats = store.ingest(&batch(&account, mail, None)).await.unwrap();
    let chat = chats.conversations[0];
    let events = EventBus::default();
    let notifier = Arc::new(RecordingNotifier::new());
    let mut receiver = events.subscribe();
    let service = JoinService::new(store.clone(), events, notifier.clone());

    service.join(&addr(WORK), &addr(HOME)).await.unwrap();
    let mut heard = Vec::new();
    while let Some(event) = receiver.try_recv() {
        heard.push(event);
    }
    let messages = CoreEvent::MessagesChanged { conversation: chat };
    let list = CoreEvent::ConversationsChanged {
        account: account.id,
    };
    assert!(heard.contains(&messages) && heard.contains(&list));
    // Their buttons would act on a chat that is gone.
    assert_eq!(notifier.withdrawn(), chats.conversations);

    service.separate(&addr(HOME)).await.unwrap();
    assert_eq!(receiver.try_recv(), Some(messages));
    assert_eq!(store.joined_addresses().await.unwrap(), []);
}

/// "Notes to self" is no chat with somebody.
#[tokio::test]
async fn an_address_of_the_users_own_cannot_be_joined() {
    let store = Arc::new(InMemoryStore::new());
    store.insert_account(&account()).await.unwrap();
    let service = JoinService::new(
        store.clone(),
        EventBus::default(),
        Arc::new(RecordingNotifier::new()),
    );
    for (address, other) in [(OWNER, HOME), (HOME, OWNER)] {
        let refused = service.join(&addr(address), &addr(other)).await;
        assert!(matches!(refused, Err(CoreError::Validation(_))));
    }
    assert_eq!(store.joined_addresses().await.unwrap(), []);
}
