//! Draft cases of the [`Store`] contract (ADR 0009, spec §2.3).

use super::setup;
use crate::model::{Account, Draft, DraftAttachment, FiledMessage, OutboxJob};
use crate::ports::{QueuedSend, Store};
use crate::testing::fixtures::{account_at, incoming, mailbox};
use crate::{BlobId, ConversationId, CoreError, Timestamp};

/// Queues a message from the owner to Anna and returns its job.
async fn queued(store: &dyn Store, account: &Account, id: &str, at: i64) -> OutboxJob {
    let message = incoming(id, account.address.as_str(), &["anna@pulse.example"], at);
    store
        .enqueue(&QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(&account.address, message),
            mime_blob: BlobId::new(),
            now: Timestamp::from_millis(at),
        })
        .await
        .unwrap()
}

fn draft(account: &Account, conversation: ConversationId, text: &str, files: usize) -> Draft {
    Draft {
        conversation_id: conversation,
        account_id: account.id,
        body_text: text.into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: (0..files)
            .map(|index| DraftAttachment {
                file_name: format!("file-{index}.pdf"),
                mime_type: "application/pdf".into(),
                size: 10,
                blob: BlobId::new(),
            })
            .collect(),
        updated_at: Timestamp::from_millis(5_000),
    }
}

/// A draft is stored and read back whole; saving a new one returns the
/// blobs only the old one used; an empty draft deletes it.
pub async fn drafts_are_replaced_and_empty_ones_deleted(store: &dyn Store) {
    let account = setup(store).await;
    let chat = store
        .open_direct(
            account.id,
            &mailbox("anna@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let mut first = draft(&account, chat.id, "Привет, Anna", 2);
    first.bcc = vec![mailbox("dana@pulse.example", Some("Dana"))];
    assert!(store.save_draft(&first).await.unwrap().is_empty());
    assert_eq!(store.draft(chat.id).await.unwrap(), Some(first.clone()));

    let mut second = draft(&account, chat.id, "Hello", 0);
    second.attachments.push(first.attachments[1].clone());
    let unused = store.save_draft(&second).await.unwrap();
    assert_eq!(unused, vec![first.attachments[0].blob]);
    assert_eq!(store.draft(chat.id).await.unwrap(), Some(second.clone()));

    let blank = draft(&account, chat.id, "  ", 0);
    assert_eq!(
        store.save_draft(&blank).await.unwrap(),
        vec![second.attachments[0].blob]
    );
    assert_eq!(store.draft(chat.id).await.unwrap(), None);
    assert!(store.delete_draft(chat.id).await.unwrap().is_empty());
}

/// A draft names its own account's conversation and replies only inside it.
pub async fn invalid_drafts_are_refused(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("other@pulse.example");
    store.insert_account(&other).await.unwrap();
    let chat = store
        .open_direct(
            account.id,
            &mailbox("anna@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let elsewhere = queued(store, &account, "x1@pulse.example", 2).await;
    let other_chat = store
        .open_direct(
            account.id,
            &mailbox("ben@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();

    let wrong_account = draft(&other, chat.id, "hi", 0);
    let mut foreign_reply = draft(&account, other_chat.id, "hi", 0);
    foreign_reply.reply_to = Some(elsewhere.message_id);
    for refused in [wrong_account, foreign_reply] {
        assert!(matches!(
            store.save_draft(&refused).await,
            Err(CoreError::Validation(_))
        ));
    }
    let missing = draft(&account, ConversationId::new(), "hi", 0);
    assert!(matches!(
        store.save_draft(&missing).await,
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(store.draft(other_chat.id).await.unwrap(), None);
}
