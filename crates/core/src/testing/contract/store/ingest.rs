//! Ingest cases of the [`Store`] contract: filing, dedup, categories (spec §3, §3.1).

use super::setup;
use crate::model::{
    AttachmentMeta, Category, ConversationKey, Direction, MessageKind, MessageLocation,
    MessageStatus,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, addr, batch, incoming, mailbox};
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
