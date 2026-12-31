//! Tests of [`ConversationService`](super::ConversationService).

use super::*;
// Repo traits must be in scope to call their methods on a concrete store.
use crate::model::{Account, FiledMessage};
use crate::ports::{
    AccountRepo, BlockedSenderRepo, ConversationRepo, JoinedAddressRepo, MessageRepo, OutboxRepo,
    QueuedSend, SettingsRepo,
};
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming, mailbox};
use crate::testing::{FakeAddressBook, FixedClock, InMemoryStore};
use crate::{BlobId, Timestamp};

struct Setup {
    store: Arc<InMemoryStore>,
    system_book: Arc<FakeAddressBook>,
    book: Arc<AddressBookService>,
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
    let address_book = Arc::new(FakeAddressBook::new());
    let book = AddressBookService::new(address_book.clone(), store.clone(), EventBus::default());
    let book = Arc::new(book);
    let service = ConversationService::new(store.clone(), clock, events, book.clone());
    Setup {
        store,
        system_book: address_book,
        book,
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

const ANNA: &str = "anna@work.example";
const STRANGER: &str = "x@other.example";

impl Setup {
    /// Stores a letter from `from`, who calls themselves Anna Novak; its chat.
    async fn letter(&self, id: &str, from: &str) -> ConversationId {
        let mut message = incoming(id, from, &[OWNER], 1_000);
        message.from = mailbox(from, Some("Anna Novak"));
        self.stored(message).await
    }

    /// Stores what the user wrote to `to`; its chat.
    async fn answer(&self, id: &str, to: &str) -> ConversationId {
        self.stored(incoming(id, OWNER, &[to], 2_000)).await
    }

    async fn stored(&self, message: crate::model::IncomingMessage) -> ConversationId {
        let mail = batch(&self.account, vec![message], None);
        self.store.ingest(&mail).await.unwrap().conversations[0]
    }

    async fn namesake(&self, chat: ConversationId) -> Option<String> {
        let row = self.service.chat(chat).await.unwrap();
        let query = ChatListQuery::new(row.category);
        let query = if row.archived {
            query.archived()
        } else {
            query
        };
        let listed = self.service.chat_list(&query).await.unwrap();
        let mut listed = listed.into_iter();
        let listed = listed.find(|one| one.conversation_id == chat).unwrap();
        assert!(listed == row, "the list and the chat say the same");
        row.namesake.map(|address| address.to_string())
    }
}

/// Somebody else's name on a new address is noticed until the user answers.
#[tokio::test]
async fn a_known_name_on_a_new_address_is_noticed_until_the_user_answers() {
    let s = setup().await;
    let anna = s.letter("a1@x.example", ANNA).await;
    let stranger = s.letter("s1@x.example", STRANGER).await;
    assert_eq!(s.namesake(stranger).await, None, "the user knows neither");
    s.answer("a2@x.example", ANNA).await;
    assert_eq!(s.namesake(stranger).await.as_deref(), Some(ANNA));
    assert_eq!(s.namesake(anna).await, None);
    s.answer("s2@x.example", STRANGER).await;
    assert_eq!(s.namesake(stranger).await, None);
}

#[tokio::test]
async fn a_confirmed_joined_or_blocked_sender_is_not_warned_of() {
    let mut s = setup().await;
    s.letter("a1@x.example", ANNA).await;
    s.answer("a2@x.example", ANNA).await;
    let fine = s.letter("f1@x.example", "f@other.example").await;
    let spam = s.letter("b1@x.example", "b@other.example").await;
    let same = s.letter("h1@x.example", "anna@home.example").await;
    for chat in [fine, spam, same] {
        assert_eq!(s.namesake(chat).await.as_deref(), Some(ANNA));
    }

    s.service
        .confirm_sender(&addr("f@other.example"))
        .await
        .unwrap();
    let account = s.account.id;
    assert_eq!(
        s.receiver.recv().await,
        Some(CoreEvent::ConversationsChanged { account })
    );
    assert_eq!(s.namesake(fine).await, None);
    s.store
        .block_sender(&addr("b@other.example"))
        .await
        .unwrap();
    assert_eq!(s.namesake(spam).await, None);
    let (work, home) = (addr(ANNA), addr("anna@home.example"));
    s.store.join_addresses(&work, &home).await.unwrap();
    let next = s.letter("h2@x.example", "anna@home.example").await;
    assert_eq!(s.namesake(next).await, None);
}

/// Lists send in many names from one address, and in one name from many.
#[tokio::test]
async fn newsletters_and_threads_are_not_warned_of() {
    let s = setup().await;
    s.letter("a1@x.example", ANNA).await;
    s.answer("a2@x.example", ANNA).await;
    let from_list = s.letter("n1@x.example", "no-reply@list.example").await;
    let row = s.service.chat(from_list).await.unwrap();
    assert_eq!(row.category, Category::Newsletter);
    assert_eq!(s.namesake(from_list).await, None);
    let mut thread = incoming("t1@x.example", STRANGER, &[OWNER, "ben@x.example"], 1_000);
    thread.from = mailbox(STRANGER, Some("Anna Novak"));
    thread.subject = Some("Anna Novak".into());
    let thread = s.stored(thread).await;
    assert_eq!(s.namesake(thread).await, None);
}

#[tokio::test]
async fn the_address_book_knows_names_while_it_is_shown() {
    let s = setup().await;
    s.system_book.add("Anna Novak", &[ANNA]);
    let stranger = s.letter("s1@x.example", STRANGER).await;
    assert_eq!(s.namesake(stranger).await, None);
    let mut settings = s.store.settings().await.unwrap();
    settings.show_contacts = true;
    s.store.save_settings(&settings).await.unwrap();
    s.book.read().await.unwrap();
    assert_eq!(s.namesake(stranger).await.as_deref(), Some(ANNA));
}

/// Nothing went out, so the address is as new as before.
#[tokio::test]
async fn an_answer_that_was_cancelled_does_not_end_the_warning() {
    let s = setup().await;
    s.letter("a1@x.example", ANNA).await;
    s.answer("a2@x.example", ANNA).await;
    let stranger = s.letter("s1@x.example", STRANGER).await;
    let own = s.account.own_addresses();
    let now = Timestamp::from_millis(2_000);
    let answer = QueuedSend {
        account_id: s.account.id,
        message: FiledMessage::new(&own, incoming("s2@x.example", OWNER, &[STRANGER], 2_000)),
        mime_blob: BlobId::new(),
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let job = s.store.enqueue(&answer).await.unwrap();
    assert_eq!(s.namesake(stranger).await, None);
    s.store.cancel_job(job.id, None).await.unwrap();
    assert_eq!(s.namesake(stranger).await.as_deref(), Some(ANNA));
}

/// What search asks for its hits, some of which may be gone.
#[tokio::test]
async fn several_chats_come_in_the_order_asked_for_without_those_gone() {
    let s = setup().await;
    let anna = s.letter("a1@x.example", ANNA).await;
    s.answer("a2@x.example", ANNA).await;
    let stranger = s.letter("s1@x.example", STRANGER).await;
    let asked = [stranger, ConversationId::new(), anna];
    let chats = s.service.chats(&asked).await.unwrap();
    let ids: Vec<_> = chats.iter().map(|chat| chat.conversation_id).collect();
    assert_eq!(ids, [stranger, anna]);
    assert_eq!(chats[0].namesake, Some(addr(ANNA)));
    assert_eq!(chats[1].namesake, None);
}
