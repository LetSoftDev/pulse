//! Tests of forwarding through [`PulseCore`](super::PulseCore): the files
//! of the original go along.

use crate::facade::Pulse;
use crate::model::{Account, MessageStatus};
use crate::ports::{AccountRepo, MimeCodec, OutboxRepo};
use crate::services::SendRequest;
use crate::testing::fixtures::addr;
use crate::testing::{FakeCore, FakeMimeCodec};
use crate::{ConversationId, CoreError, MessageId};

/// Anna's message with `plan.pdf`, and a chat with Boris to forward it to.
async fn fixture() -> (FakeCore, MessageId, ConversationId) {
    let fake = FakeCore::new().await;
    let (anna, _) = fake.seed_with_attachment("f1@pulse.example", b"%PDF").await;
    let page = fake.core.conversation_page(anna, None, 1).await.unwrap();
    let boris = fake
        .core
        .start_chat(fake.world.account.id, "boris@pulse.example".into(), None)
        .await
        .unwrap();
    (fake, page[0].message.id, boris)
}

fn forward(original: MessageId, to: ConversationId) -> SendRequest {
    SendRequest {
        conversation: to,
        body_text: String::new(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: Some(original),
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

#[tokio::test]
async fn a_forward_carries_the_originals_files_and_needs_no_text() {
    let (fake, original, boris) = fixture().await;

    let job = fake
        .core
        .send_message(forward(original, boris))
        .await
        .unwrap();

    let page = fake.core.conversation_page(boris, None, 10).await.unwrap();
    let sent = &page[0].message;
    assert_eq!(sent.status, MessageStatus::Sending);
    assert_eq!(sent.attachments[0].meta.file_name, "plan.pdf");
    let job = fake.world.store.outbox_job(job).await.unwrap();
    let mime = crate::ports::BlobStore::get(&*fake.world.blobs, job.mime_blob)
        .await
        .unwrap();
    let content = FakeMimeCodec
        .attachment_content(mime, sent.attachments[0].meta.part_path.clone())
        .await
        .unwrap();
    assert_eq!(content, b"%PDF");
}

/// Every address of the user's own stands for "Notes to self".
#[tokio::test]
async fn a_message_is_forwarded_to_another_address_of_ones_own() {
    let (fake, original, _) = fixture().await;
    let alias = addr("me@other.example");
    let account = Account {
        aliases: vec![alias.clone()],
        ..fake.world.account.clone()
    };
    fake.world.store.update_account(&account).await.unwrap();
    let to = alias.to_string();
    let notes = fake.core.start_chat(account.id, to, None).await.unwrap();
    let request = SendRequest {
        to: Some(alias),
        ..forward(original, notes)
    };
    fake.core.send_message(request).await.unwrap();
}

#[tokio::test]
async fn a_forward_whose_files_cannot_be_downloaded_is_not_sent() {
    let (fake, original, boris) = fixture().await;
    fake.world.server.set_offline(true);

    let result = fake.core.send_message(forward(original, boris)).await;

    assert!(matches!(result, Err(CoreError::Network(_))), "{result:?}");
    let page = fake.core.conversation_page(boris, None, 10).await.unwrap();
    assert!(page.is_empty());
}

/// Passing an encrypted message on in the open is the user's decision, not
/// a side effect of *Forward*.
#[tokio::test]
async fn an_encrypted_message_is_forwarded_only_on_consent() {
    let (fake, _, boris) = fixture().await;
    let world = &fake.world;
    world.keys.enable(world.account.id).await.unwrap();
    let content = "Subject: The plan\r\nAttachment: application/pdf 25 plan.pdf\r\n\r\nAt noon";
    let raw = world.encrypted("e1@pulse.example", content, None).await;
    let original = world.arrive(&raw).await;

    let refused = fake.core.send_message(forward(original, boris)).await;

    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
    let agreed = SendRequest {
        reveals_encrypted: true,
        ..forward(original, boris)
    };
    fake.core.send_message(agreed).await.unwrap();
    let page = fake.core.conversation_page(boris, None, 10).await.unwrap();
    assert_eq!(page[0].message.attachments.len(), 1, "its file, decrypted");
}

/// Passed on encrypted, it needs no consent.
#[tokio::test]
async fn an_encrypted_message_is_forwarded_encrypted() {
    let (fake, _, boris) = fixture().await;
    let world = &fake.world;
    world.keys.enable(world.account.id).await.unwrap();
    world.knows_key("boris@pulse.example", false).await;
    let raw = world.encrypted("e1@pulse.example", "\r\nAt noon", None);
    let original = world.arrive(&raw.await).await;
    let sealed = SendRequest {
        encrypted: true,
        ..forward(original, boris)
    };

    fake.core.send_message(sealed).await.unwrap();

    let page = fake.core.conversation_page(boris, None, 10).await.unwrap();
    assert!(page[0].message.encryption.is_some());
}

/// There is nothing to forward but an empty letter.
#[tokio::test]
async fn a_message_that_was_not_decrypted_is_not_forwarded() {
    let (fake, _, boris) = fixture().await;
    let raw = FakeMimeCodec::encrypted("e1@pulse.example", "anna@pulse.example", &[], "x");
    let original = fake.world.arrive(&raw).await;
    let request = SendRequest {
        reveals_encrypted: true,
        ..forward(original, boris)
    };
    let refused = fake.core.send_message(request).await;
    assert!(
        matches!(refused, Err(CoreError::Validation(_))),
        "{refused:?}"
    );
}
