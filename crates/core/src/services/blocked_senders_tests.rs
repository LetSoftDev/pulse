//! Tests of [`BlockService`](super::BlockService).

use super::*;
use crate::ports::AccountRepo;
use crate::testing::InMemoryStore;
use crate::testing::fixtures::{OWNER, account, account_at, addr};

/// Every account's list is read again: the block holds for all of them.
#[tokio::test]
async fn every_account_hears_of_a_block() {
    let store = Arc::new(InMemoryStore::new());
    let accounts = [account(), account_at("other@pulse.example")];
    for account in &accounts {
        store.insert_account(account).await.unwrap();
    }
    let events = EventBus::default();
    let mut receiver = events.subscribe();
    let service = BlockService::new(store, events);
    let spam = addr("win@casino.example");

    service.block(&spam).await.unwrap();
    assert_eq!(
        service.blocked().await.unwrap(),
        std::slice::from_ref(&spam)
    );
    service.unblock(&spam).await.unwrap();
    assert_eq!(service.blocked().await.unwrap(), []);

    for account in accounts.iter().chain(&accounts) {
        let changed = CoreEvent::ConversationsChanged {
            account: account.id,
        };
        assert_eq!(receiver.try_recv(), Some(changed));
    }
}

/// It would hide "Notes to self".
#[tokio::test]
async fn an_address_of_the_users_own_cannot_be_blocked() {
    let store = Arc::new(InMemoryStore::new());
    let mut account = account();
    account.aliases = vec![addr("me@work.example")];
    store.insert_account(&account).await.unwrap();
    let service = BlockService::new(store, EventBus::default());
    for own in [OWNER, "me@work.example"] {
        let refused = service.block(&addr(own)).await;
        assert!(
            matches!(refused, Err(CoreError::Validation(_))),
            "{refused:?}"
        );
    }
    assert_eq!(service.blocked().await.unwrap(), []);
}
