//! Tests of [`ConversationService`](super::ConversationService).

use super::*;
// Repo traits must be in scope to call their methods on a concrete store.
use crate::model::Account;
use crate::ports::{AccountRepo, ConversationRepo, MessageRepo};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming};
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

/// "Notes to self" is one chat, whichever of their addresses the user types.
#[tokio::test]
async fn a_chat_with_ones_other_address_is_notes_to_self() {
    let s = setup().await;
    let account = Account {
        aliases: vec![addr("me@work.example")],
        ..s.account.clone()
    };
    s.store.update_account(&account).await.unwrap();
    let start = async |address| s.service.start_chat(account.id, address, None).await;
    let notes = start("me@work.example").await.unwrap();
    assert_eq!(start(OWNER).await.unwrap(), notes);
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
async fn mark_unread_notifies_only_when_something_changed() {
    let mut s = setup().await;
    let id = chat_with_one_message(&s).await;
    assert_eq!(s.service.mark_unread(id).await.unwrap(), None);
    assert!(s.receiver.try_recv().is_none(), "it was unread already");
    let read = s.service.mark_read(id).await.unwrap();
    while s.receiver.try_recv().is_some() {}

    assert_eq!(s.service.mark_unread(id).await.unwrap(), Some(read[0]));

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
}

async fn chat_with_one_message(s: &Setup) -> ConversationId {
    let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    s.store
        .ingest(&batch(&s.account, vec![message], None))
        .await
        .unwrap()
        .conversations[0]
}

#[tokio::test]
async fn archive_hides_the_conversation_and_notifies() {
    let mut s = setup().await;
    let id = chat_with_one_message(&s).await;
    s.service.archive(id).await.unwrap();
    assert!(
        s.service
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        s.receiver.try_recv().unwrap(),
        CoreEvent::ConversationsChanged {
            account: s.account.id
        }
    );
}

#[tokio::test]
async fn pin_and_mute_show_in_the_row_and_notify() {
    let mut s = setup().await;
    let id = chat_with_one_message(&s).await;
    s.service.set_pinned(id, true).await.unwrap();
    s.service.set_muted(id, true).await.unwrap();
    let row = s.service.chat(id).await.unwrap();
    assert!(row.pinned && row.muted);
    for _ in 0..2 {
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: s.account.id
            }
        );
    }
}

#[tokio::test]
async fn unarchive_brings_the_conversation_back() {
    let mut s = setup().await;
    let id = chat_with_one_message(&s).await;
    s.service.archive(id).await.unwrap();
    s.service.unarchive(id).await.unwrap();
    let chats = s
        .service
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].conversation_id, id);
    for _ in 0..2 {
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: s.account.id
            }
        );
    }
}

#[tokio::test]
async fn classify_moves_the_conversation_and_none_restores_the_automatic_category() {
    let mut s = setup().await;
    let id = chat_with_one_message(&s).await;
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
    assert!(
        s.service
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .is_empty()
    );

    s.service.classify(id, None).await.unwrap();
    assert_eq!(
        s.service
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .len(),
        1
    );
    for _ in 0..2 {
        assert_eq!(
            s.receiver.try_recv().unwrap(),
            CoreEvent::ConversationsChanged {
                account: s.account.id
            }
        );
    }
}

#[tokio::test]
async fn messages_page_raises_limit_zero_to_one() {
    let s = setup().await;
    let id = chat_with_one_message(&s).await;
    assert_eq!(s.service.messages_page(id, None, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn messages_page_caps_the_limit_at_max_page() {
    let s = setup().await;
    let total = i64::from(ConversationService::MAX_PAGE) + 1;
    let messages = (0..total)
        .map(|n| {
            incoming(
                &format!("m{n}@pulse.example"),
                "anna@pulse.example",
                &[OWNER],
                1_000 + n,
            )
        })
        .collect();
    let id = s
        .store
        .ingest(&batch(&s.account, messages, None))
        .await
        .unwrap()
        .conversations[0];
    let page = s.service.messages_page(id, None, 10_000).await.unwrap();
    assert_eq!(page.len(), ConversationService::MAX_PAGE as usize);
}

#[tokio::test]
async fn chat_list_caps_the_limit_at_max_limit() {
    let s = setup().await;
    let total = i64::from(ChatListQuery::MAX_LIMIT) + 1;
    let messages = (0..total)
        .map(|n| {
            incoming(
                &format!("m{n}@pulse.example"),
                &format!("peer{n}@pulse.example"),
                &[OWNER],
                1_000 + n,
            )
        })
        .collect();
    s.store
        .ingest(&batch(&s.account, messages, None))
        .await
        .unwrap();
    let query = ChatListQuery {
        limit: u32::MAX,
        ..ChatListQuery::new(Category::Chat)
    };
    let rows = s.service.chat_list(&query).await.unwrap();
    assert_eq!(rows.len(), ChatListQuery::MAX_LIMIT as usize);
}

#[tokio::test]
async fn unknown_ids_are_not_found_and_publish_nothing() {
    let mut s = setup().await;
    let missing = ConversationId::new();
    assert!(matches!(
        s.service.mark_read(missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.mark_unread(missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.archive(missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.unarchive(missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.set_pinned(missing, true).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.set_muted(missing, true).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        s.service.classify(missing, None).await,
        Err(CoreError::NotFound(_))
    ));
    let unknown_account = AccountId::new();
    let started = s
        .service
        .start_chat(unknown_account, "julia@pulse.example", None)
        .await;
    assert!(matches!(started, Err(CoreError::NotFound(_))));
    assert!(s.receiver.try_recv().is_none());
}

#[tokio::test]
async fn chat_matches_its_chat_list_row() {
    let s = setup().await;
    let older = incoming("m1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let mut newer = incoming("m2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    newer.body_text = "\n  Shall I say 10?\nsecond line".into();
    s.store
        .ingest(&batch(&s.account, vec![older, newer], None))
        .await
        .unwrap();
    let rows = s
        .service
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    let chat = s.service.chat(rows[0].conversation_id).await.unwrap();
    assert_eq!(chat, rows[0]);
    assert_eq!(chat.preview.as_deref(), Some("Shall I say 10?"));
    assert_eq!(chat.unread_count, 2);
}

#[tokio::test]
async fn an_empty_chat_has_no_preview() {
    let s = setup().await;
    let id = s
        .service
        .start_chat(s.account.id, "julia@pulse.example", None)
        .await
        .unwrap();
    let chat = s.service.chat(id).await.unwrap();
    assert_eq!(chat.conversation_id, id);
    assert_eq!(chat.preview, None);
    assert_eq!(chat.last_direction, None);
    assert_eq!(chat.last_status, None);
}

#[tokio::test]
async fn a_chat_says_archived_and_manual() {
    let s = setup().await;
    let id = s
        .service
        .start_chat(s.account.id, "julia@pulse.example", None)
        .await
        .unwrap();
    s.service.archive(id).await.unwrap();
    s.service
        .classify(id, Some(Category::Newsletter))
        .await
        .unwrap();
    let chat = s.service.chat(id).await.unwrap();
    assert!(chat.archived);
    assert!(chat.manual_category);
}

#[tokio::test]
async fn a_missing_chat_is_not_found() {
    let s = setup().await;
    let error = s.service.chat(ConversationId::new()).await.unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
}

#[tokio::test]
async fn a_chat_of_an_account_being_removed_is_not_found() {
    let s = setup().await;
    let id = s
        .service
        .start_chat(s.account.id, "julia@pulse.example", None)
        .await
        .unwrap();
    s.store.begin_account_deletion(s.account.id).await.unwrap();
    let error = s.service.chat(id).await.unwrap_err();
    assert!(matches!(error, CoreError::NotFound(_)), "{error:?}");
}
