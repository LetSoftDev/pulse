//! [`Store`] contract (spec §3, §3.1, §4).

use crate::model::{
    Account, AttachmentMeta, Category, CategorySource, ConversationKey, Direction, FolderCursor,
    MessageKind, MessageLocation, MessageStatus,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account, addr, batch, incoming, mailbox};
use crate::views::ChatListQuery;
use crate::{AccountId, ConversationId, CoreError, MessageId, Timestamp};

async fn setup(store: &dyn Store) -> Account {
    let account = account();
    store.insert_account(&account).await.unwrap();
    account
}

/// Accounts can be stored, read, listed and deleted; addresses are unique.
pub async fn account_roundtrip(store: &dyn Store) {
    let account = account();
    store.insert_account(&account).await.unwrap();
    assert_eq!(store.account(account.id).await.unwrap(), account);
    assert_eq!(store.accounts().await.unwrap(), vec![account.clone()]);
    let duplicate = Account {
        id: AccountId::new(),
        ..account.clone()
    };
    assert!(matches!(
        store.insert_account(&duplicate).await,
        Err(CoreError::Validation(_))
    ));
    store.delete_account(account.id).await.unwrap();
    assert!(matches!(
        store.account(account.id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.delete_account(account.id).await,
        Err(CoreError::NotFound(_))
    ));
}

/// An incoming one-to-one message creates a chat, a contact and an unread
/// message.
pub async fn ingest_creates_direct_conversation_and_contact(store: &dyn Store) {
    let account = setup(store).await;
    let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(outcome.inserted.len(), 1);
    assert_eq!(outcome.duplicates, 0);
    assert_eq!(outcome.conversations.len(), 1);

    let conversation = store.conversation(outcome.conversations[0]).await.unwrap();
    assert_eq!(
        conversation.key,
        ConversationKey::Direct {
            peer: addr("anna@pulse.example")
        }
    );
    assert_eq!(conversation.category, Category::Chat);
    assert_eq!(conversation.unread_count, 1);
    assert_eq!(
        conversation.last_message_at,
        Some(Timestamp::from_millis(1_000))
    );
    assert_eq!(conversation.created_at, Timestamp::from_millis(10_000));

    let page = store
        .messages_page(conversation.id, None, 50)
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, outcome.inserted[0]);
    assert_eq!(page[0].direction, Direction::Incoming);
    assert_eq!(page[0].status, MessageStatus::Received);
    assert_eq!(store.contacts("anna", 10).await.unwrap().len(), 1);
}

/// Every field of a message survives storage.
pub async fn message_roundtrip_keeps_all_fields(store: &dyn Store) {
    let account = setup(store).await;
    let mut message = incoming("full@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.from = mailbox("anna@pulse.example", Some("Anna"));
    message.to = vec![mailbox(OWNER, Some("Me"))];
    message.cc = vec![
        mailbox("marek@pulse.example", Some("Marek")),
        mailbox("julia@pulse.example", None),
    ];
    message.in_reply_to = Some("parent@pulse.example".into());
    message.references = vec!["root@pulse.example".into(), "parent@pulse.example".into()];
    message.subject = Some("Контракт 📄".into());
    message.quoted_text = Some("> earlier".into());
    message.body_html = Some("<p>Hi</p>".into());
    message.seen = true;
    message.attachments = vec![AttachmentMeta {
        part_path: "2".into(),
        file_name: "Contract.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 1_100_000,
    }];
    let outcome = store
        .ingest(&batch(&account, vec![message.clone()], None))
        .await
        .unwrap();

    let stored = store.message(outcome.inserted[0]).await.unwrap();
    assert_eq!(stored.account_id, account.id);
    assert_eq!(stored.message_id_header, "full@pulse.example");
    assert_eq!(stored.kind, MessageKind::Multi);
    assert_eq!(stored.from, message.from);
    assert_eq!(stored.to, message.to);
    assert_eq!(stored.cc, message.cc);
    assert_eq!(stored.in_reply_to, message.in_reply_to);
    assert_eq!(stored.references, message.references);
    assert_eq!(stored.date, message.date);
    assert_eq!(stored.subject, message.subject);
    assert_eq!(stored.body_text, message.body_text);
    assert_eq!(stored.quoted_text, message.quoted_text);
    assert_eq!(stored.body_html, message.body_html);
    assert!(stored.seen);
    assert_eq!(stored.attachments.len(), 1);
    assert_eq!(stored.attachments[0].message_id, stored.id);
    assert_eq!(stored.attachments[0].meta, message.attachments[0]);
    assert_eq!(stored.attachments[0].blob, None);
    assert!(matches!(
        store.message(MessageId::new()).await,
        Err(CoreError::NotFound(_))
    ));
}

/// The same message seen in two folders (or twice in a batch) is stored once.
pub async fn ingest_is_idempotent_across_folders(store: &dyn Store) {
    let account = setup(store).await;
    let mut inbox = incoming("dup@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    inbox.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 1,
        uid: 10,
    });
    let mut all_mail = inbox.clone();
    all_mail.location = Some(MessageLocation {
        folder: "[Gmail]/All Mail".into(),
        uidvalidity: 7,
        uid: 99,
    });

    store
        .ingest(&batch(&account, vec![inbox.clone()], None))
        .await
        .unwrap();
    let second = store
        .ingest(&batch(&account, vec![all_mail, inbox], None))
        .await
        .unwrap();
    assert!(second.inserted.is_empty());
    assert_eq!(second.duplicates, 2);
    assert!(second.conversations.is_empty());

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].unread_count, 1);
    assert_eq!(
        store
            .messages_page(chats[0].conversation_id, None, 50)
            .await
            .unwrap()
            .len(),
        1
    );
}

/// A sender of only bulk mail is a newsletter until the user writes to them.
pub async fn newsletter_becomes_chat_when_user_writes(store: &dyn Store) {
    let account = setup(store).await;
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 1_000);
    news.headers.list_unsubscribe = true;
    let first = store
        .ingest(&batch(&account, vec![news], None))
        .await
        .unwrap();
    let id = first.conversations[0];
    assert_eq!(
        store.conversation(id).await.unwrap().category,
        Category::Newsletter
    );

    let reply = incoming("r1@pulse.example", OWNER, &["news@shop.example"], 2_000);
    let second = store
        .ingest(&batch(&account, vec![reply], None))
        .await
        .unwrap();
    assert_eq!(second.conversations, vec![id]);
    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.category, Category::Chat);
    assert_eq!(conversation.unread_count, 1);

    let page = store.messages_page(id, None, 50).await.unwrap();
    assert_eq!(page[1].direction, Direction::Outgoing);
    assert_eq!(page[1].status, MessageStatus::Sent);
    assert!(page[1].seen);
}

/// Multi-party mail forms a thread under "Other mail", joined by references.
pub async fn multi_party_messages_form_a_thread(store: &dyn Store) {
    let account = setup(store).await;
    let root = incoming(
        "t1@pulse.example",
        "anna@pulse.example",
        &[OWNER, "marek@pulse.example"],
        1_000,
    );
    let mut reply = incoming(
        "t2@pulse.example",
        "marek@pulse.example",
        &[OWNER, "anna@pulse.example"],
        2_000,
    );
    reply.in_reply_to = Some("t1@pulse.example".into());
    reply.references = vec!["t1@pulse.example".into()];
    let outcome = store
        .ingest(&batch(&account, vec![root, reply], None))
        .await
        .unwrap();
    assert_eq!(outcome.inserted.len(), 2);
    assert_eq!(outcome.conversations.len(), 1);

    let conversation = store.conversation(outcome.conversations[0]).await.unwrap();
    assert_eq!(
        conversation.key,
        ConversationKey::Thread {
            root: "t1@pulse.example".into()
        }
    );
    assert_eq!(conversation.category, Category::OtherMail);
    assert_eq!(conversation.title.as_deref(), Some("Hello"));
    assert!(
        store.contacts("", 10).await.unwrap().is_empty(),
        "threads create no contacts"
    );
}

/// A category chosen by the user survives new mail until reset.
pub async fn manual_category_is_sticky(store: &dyn Store) {
    let account = setup(store).await;
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 1_000);
    news.headers.list_unsubscribe = true;
    let mut more_news = incoming("n2@pulse.example", "news@shop.example", &[OWNER], 2_000);
    more_news.headers.list_unsubscribe = true;
    let id = store
        .ingest(&batch(&account, vec![news], None))
        .await
        .unwrap()
        .conversations[0];

    store.set_category(id, Some(Category::Chat)).await.unwrap();
    store
        .ingest(&batch(&account, vec![more_news], None))
        .await
        .unwrap();
    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.category, Category::Chat);
    assert_eq!(conversation.category_source, CategorySource::Manual);

    store.set_category(id, None).await.unwrap();
    let conversation = store.conversation(id).await.unwrap();
    assert_eq!(conversation.category, Category::Newsletter);
    assert_eq!(conversation.category_source, CategorySource::Auto);
    assert!(matches!(
        store.set_category(ConversationId::new(), None).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Archiving hides a conversation; new incoming mail brings it back.
pub async fn incoming_message_unarchives(store: &dyn Store) {
    let account = setup(store).await;
    let first = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let id = store
        .ingest(&batch(&account, vec![first], None))
        .await
        .unwrap()
        .conversations[0];

    store.set_archived(id, true).await.unwrap();
    let chats = ChatListQuery::new(Category::Chat);
    assert!(store.chat_list(&chats).await.unwrap().is_empty());
    assert_eq!(
        store
            .chat_list(&chats.clone().archived())
            .await
            .unwrap()
            .len(),
        1
    );

    let second = incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    store
        .ingest(&batch(&account, vec![second], None))
        .await
        .unwrap();
    assert_eq!(store.chat_list(&chats).await.unwrap().len(), 1);
    assert!(matches!(
        store.set_archived(ConversationId::new(), true).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Marking read returns exactly the unread incoming messages, oldest first.
pub async fn mark_read_returns_unread_messages(store: &dyn Store) {
    let account = setup(store).await;
    let first = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let second = incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    let mut already_read = incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000);
    already_read.seen = true;
    let outcome = store
        .ingest(&batch(&account, vec![first, second, already_read], None))
        .await
        .unwrap();
    let id = outcome.conversations[0];
    assert_eq!(store.conversation(id).await.unwrap().unread_count, 2);

    assert_eq!(
        store.mark_read(id).await.unwrap(),
        outcome.inserted[..2].to_vec()
    );
    assert_eq!(store.conversation(id).await.unwrap().unread_count, 0);
    assert!(store.mark_read(id).await.unwrap().is_empty());
    assert!(
        store
            .messages_page(id, None, 10)
            .await
            .unwrap()
            .iter()
            .all(|message| message.seen)
    );
    assert!(matches!(
        store.mark_read(ConversationId::new()).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Pages hold the newest messages before a given message, returned oldest
/// first. Messages sharing a date are never skipped (Date headers have
/// one-second resolution, so ties are common).
pub async fn messages_page_is_oldest_first_and_paginates(store: &dyn Store) {
    let account = setup(store).await;
    let messages = vec![
        incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000),
        incoming("a3@pulse.example", "anna@pulse.example", &[OWNER], 3_000),
        incoming("a2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
        incoming("b2@pulse.example", "anna@pulse.example", &[OWNER], 2_000),
    ];
    let id = store
        .ingest(&batch(&account, messages, None))
        .await
        .unwrap()
        .conversations[0];

    let headers = |page: &[crate::model::Message]| {
        page.iter()
            .map(|m| m.message_id_header.clone())
            .collect::<Vec<_>>()
    };
    // Same date: storage (ingest) order decides, so a2 comes before b2.
    let newest = store.messages_page(id, None, 2).await.unwrap();
    assert_eq!(
        headers(&newest),
        vec!["b2@pulse.example", "a3@pulse.example"]
    );
    let older = store
        .messages_page(id, Some(newest[0].id), 2)
        .await
        .unwrap();
    assert_eq!(
        headers(&older),
        vec!["a1@pulse.example", "a2@pulse.example"],
        "the tie with b2 is kept"
    );
    let oldest = store.messages_page(id, Some(older[0].id), 2).await.unwrap();
    assert!(oldest.is_empty());

    assert!(
        store
            .messages_page(ConversationId::new(), None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .messages_page(id, Some(MessageId::new()), 10)
            .await
            .unwrap()
            .is_empty(),
        "unknown `before`"
    );
}

/// "New chat" creates one empty chat per person, listed under Chats.
pub async fn open_direct_is_idempotent_and_listed(store: &dyn Store) {
    let account = setup(store).await;
    let julia = mailbox("julia@pulse.example", Some("Julia"));
    let first = store
        .open_direct(account.id, &julia, Timestamp::from_millis(5))
        .await
        .unwrap();
    let second = store
        .open_direct(account.id, &julia, Timestamp::from_millis(6))
        .await
        .unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(first.category, Category::Chat);

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title.as_deref(), Some("Julia"));
    assert_eq!(chats[0].preview, None);
    assert_eq!(chats[0].last_status, None);
    let missing = store
        .open_direct(AccountId::new(), &julia, Timestamp::from_millis(7))
        .await;
    assert!(matches!(missing, Err(CoreError::NotFound(_))));
}

/// The chat list is ordered by activity, filtered by category and account,
/// limited, and shows the newest message.
pub async fn chat_list_orders_by_activity_and_filters(store: &dyn Store) {
    let account = setup(store).await;
    let anna = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let marek = incoming("m1@pulse.example", "marek@pulse.example", &[OWNER], 2_000);
    let mut news = incoming("n1@pulse.example", "news@shop.example", &[OWNER], 3_000);
    news.headers.list_unsubscribe = true;
    store
        .ingest(&batch(&account, vec![anna, marek, news], None))
        .await
        .unwrap();

    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let titles: Vec<_> = chats
        .iter()
        .map(|item| item.title.clone().unwrap())
        .collect();
    assert_eq!(titles, vec!["marek@pulse.example", "anna@pulse.example"]);
    assert_eq!(
        chats[0].preview.as_deref(),
        Some("Body of m1@pulse.example")
    );
    assert_eq!(chats[0].last_direction, Some(Direction::Incoming));
    assert_eq!(chats[0].last_status, Some(MessageStatus::Received));
    assert_eq!(chats[0].unread_count, 1);
    assert_eq!(chats[0].account_id, account.id);

    assert_eq!(
        store
            .chat_list(&ChatListQuery::new(Category::Newsletter))
            .await
            .unwrap()
            .len(),
        1
    );
    let limited = ChatListQuery {
        limit: 1,
        ..ChatListQuery::new(Category::Chat)
    };
    assert_eq!(store.chat_list(&limited).await.unwrap().len(), 1);
    let other_account = ChatListQuery {
        account: Some(AccountId::new()),
        ..ChatListQuery::new(Category::Chat)
    };
    assert!(store.chat_list(&other_account).await.unwrap().is_empty());
}

/// The cursor is stored with its batch; a folder reset forgets it but keeps
/// the messages.
pub async fn cursor_is_saved_with_the_batch_and_reset(store: &dyn Store) {
    let account = setup(store).await;
    let mut cursor = FolderCursor::new(account.id, "INBOX", 5, 11);
    cursor.highest_modseq = Some(u64::from(u32::MAX) + 7);
    cursor.record_backfill(3, false);
    let mut message = incoming("c1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 5,
        uid: 10,
    });
    store
        .ingest(&batch(
            &account,
            vec![message.clone()],
            Some(cursor.clone()),
        ))
        .await
        .unwrap();

    assert_eq!(
        store.cursor(account.id, "INBOX").await.unwrap(),
        Some(cursor)
    );
    assert_eq!(store.cursor(account.id, "Sent").await.unwrap(), None);

    store.reset_folder(account.id, "INBOX").await.unwrap();
    assert_eq!(store.cursor(account.id, "INBOX").await.unwrap(), None);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 6,
        uid: 1,
    });
    let again = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert_eq!(again.duplicates, 1, "messages survive a folder reset");
}

/// Deleting an account removes its conversations, messages and contacts.
pub async fn delete_account_removes_its_data(store: &dyn Store) {
    let account = setup(store).await;
    let message = incoming("a1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();

    store.delete_account(account.id).await.unwrap();
    assert!(matches!(
        store.conversation(outcome.conversations[0]).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.message(outcome.inserted[0]).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(store.contacts("anna", 10).await.unwrap().is_empty());
    assert!(
        store
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Contacts are found by name or address and sorted by display name.
pub async fn contacts_are_searchable_by_name_and_address(store: &dyn Store) {
    let account = setup(store).await;
    let now = Timestamp::from_millis(5);
    store
        .open_direct(
            account.id,
            &mailbox("julia@pulse.example", Some("Julia")),
            now,
        )
        .await
        .unwrap();
    store
        .open_direct(account.id, &mailbox("anna@pulse.example", None), now)
        .await
        .unwrap();

    let all = store.contacts("", 10).await.unwrap();
    let names: Vec<_> = all
        .iter()
        .map(|contact| contact.display_name().to_owned())
        .collect();
    assert_eq!(names, vec!["anna@pulse.example", "Julia"]);
    assert_eq!(store.contacts("JUL", 10).await.unwrap().len(), 1);
    assert_eq!(store.contacts("pulse.example", 1).await.unwrap().len(), 1);
}
