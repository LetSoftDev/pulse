//! Ingest cases of the [`Store`] contract: filing, dedup, categories (spec §3, §3.1).

use super::setup;
use crate::model::{
    AttachmentMeta, Category, ConversationKey, Direction, FolderCursor, MessageKind,
    MessageLocation, MessageStatus,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, account, account_at, addr, batch, incoming, mailbox};
use crate::views::ChatListQuery;
use crate::{CoreError, MessageId, Timestamp};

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
    assert!(!stored.html_omitted);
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

/// The flag for HTML too large to keep survives storage.
pub async fn html_omitted_is_kept(store: &dyn Store) {
    let account = setup(store).await;
    let mut message = incoming(
        "omitted@pulse.example",
        "anna@pulse.example",
        &[OWNER],
        1_000,
    );
    message.html_omitted = true;
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert!(
        store
            .message(outcome.inserted[0])
            .await
            .unwrap()
            .html_omitted
    );
}

/// A message whose HTML was omitted keeps no HTML, even when the parsed
/// message still carries some: the flag wins.
pub async fn omitted_html_is_never_stored(store: &dyn Store) {
    let account = setup(store).await;
    let mut message = incoming(
        "omitted-with-html@pulse.example",
        "anna@pulse.example",
        &[OWNER],
        1_000,
    );
    message.html_omitted = true;
    message.body_html = Some("<p>too large</p>".into());
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    let stored = store.message(outcome.inserted[0]).await.unwrap();
    assert!(stored.html_omitted);
    assert_eq!(stored.body_html, None);
}

/// A `References` header with broken entries does not block the batch: the
/// ids are normalized when the message is filed, broken entries are dropped
/// and the message is stored with the valid ones.
pub async fn invalid_references_are_dropped_and_the_message_is_stored(store: &dyn Store) {
    let account = setup(store).await;
    let mut message = incoming("refs@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.references = vec![
        "<root@pulse.example>".into(),
        "<>".into(),
        "broken\r\nid@pulse.example".into(),
        "  \r\n ".into(),
        " <parent@pulse.example> ".into(),
    ];
    let outcome = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();

    let stored = store.message(outcome.inserted[0]).await.unwrap();
    assert_eq!(
        stored.references,
        vec!["root@pulse.example", "parent@pulse.example"]
    );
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

/// An unknown account is `NotFound` and nothing of the batch is kept — not
/// even its cursor (all or nothing).
pub async fn ingest_with_unknown_account_is_not_found_and_stores_nothing(store: &dyn Store) {
    let unknown = account();
    let message = incoming("x1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let cursor = FolderCursor::new(unknown.id, "INBOX", 5, 11);
    let result = store
        .ingest(&batch(&unknown, vec![message], Some(cursor)))
        .await;
    assert!(matches!(result, Err(CoreError::NotFound(_))));

    assert_eq!(store.cursor(unknown.id, "INBOX").await.unwrap(), None);
    assert!(
        store
            .chat_list(&ChatListQuery::new(Category::Chat))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store.contacts("", 10).await.unwrap().is_empty());
}

/// The same message twice in one batch is stored once.
pub async fn duplicate_message_inside_one_batch_is_stored_once(store: &dyn Store) {
    let account = setup(store).await;
    let message = incoming("twice@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = store
        .ingest(&batch(&account, vec![message.clone(), message], None))
        .await
        .unwrap();
    assert_eq!(outcome.inserted.len(), 1);
    assert_eq!(outcome.duplicates, 1);
    let conversation = store.conversation(outcome.conversations[0]).await.unwrap();
    assert_eq!(conversation.unread_count, 1);
}

/// Message-ID uniqueness is per account: two accounts may both hold a mail
/// with the same Message-ID (for example one sent to both of them).
pub async fn dedup_is_per_account(store: &dyn Store) {
    let first = setup(store).await;
    let second = account_at("second@pulse.example");
    store.insert_account(&second).await.unwrap();

    let copy_for = |owner: &str| {
        incoming(
            "shared@pulse.example",
            "anna@pulse.example",
            &[owner],
            1_000,
        )
    };
    let one = store
        .ingest(&batch(&first, vec![copy_for(OWNER)], None))
        .await
        .unwrap();
    let two = store
        .ingest(&batch(
            &second,
            vec![copy_for("second@pulse.example")],
            None,
        ))
        .await
        .unwrap();
    assert_eq!(one.inserted.len(), 1);
    assert_eq!(two.inserted.len(), 1);
    assert_eq!(two.duplicates, 0);
    assert_ne!(one.conversations, two.conversations);

    for account in [&first, &second] {
        let query = ChatListQuery {
            account: Some(account.id),
            ..ChatListQuery::new(Category::Chat)
        };
        assert_eq!(store.chat_list(&query).await.unwrap().len(), 1);
    }
}

/// A message arriving again at a location we already know is neither an
/// error nor stored twice.
pub async fn re_ingesting_a_known_location_adds_nothing(store: &dyn Store) {
    let account = setup(store).await;
    let mut message = incoming("loc@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.location = Some(MessageLocation {
        folder: "INBOX".into(),
        uidvalidity: 1,
        uid: 10,
    });
    let first = store
        .ingest(&batch(&account, vec![message.clone()], None))
        .await
        .unwrap();
    let again = store
        .ingest(&batch(&account, vec![message], None))
        .await
        .unwrap();
    assert!(again.inserted.is_empty());
    assert_eq!(again.duplicates, 1);
    let page = store
        .messages_page(first.conversations[0], None, 10)
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
}
