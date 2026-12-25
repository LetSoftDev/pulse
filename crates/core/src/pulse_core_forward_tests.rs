//! Tests of forwarding through [`PulseCore`](super::PulseCore): the files
//! of the original go along.

use crate::facade::Pulse;
use crate::model::MessageStatus;
use crate::ports::{MimeCodec, OutboxRepo};
use crate::services::SendRequest;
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
        draft_revision: None,
        send_at: None,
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

#[tokio::test]
async fn a_forward_whose_files_cannot_be_downloaded_is_not_sent() {
    let (fake, original, boris) = fixture().await;
    fake.world.server.set_offline(true);

    let result = fake.core.send_message(forward(original, boris)).await;

    assert!(matches!(result, Err(CoreError::Network(_))), "{result:?}");
    let page = fake.core.conversation_page(boris, None, 10).await.unwrap();
    assert!(page.is_empty());
}
