//! Deletion cases of the [`Store`] contract: messages (spec §2.3).

use super::drafts::{draft, queued};
use super::setup;
use crate::model::{
    AttachmentMeta, DownloadedBlob, MessageLocation, OutboxState, ProviderKind, SendOutcome,
};
use crate::ports::Store;
use crate::testing::fixtures::{OWNER, batch, incoming};
use crate::views::ChatListQuery;
use crate::{BlobId, CoreError, MessageId, Timestamp};

/// Deleting messages recomputes their conversation's counts and last
/// activity, keeps the conversation, drops queued read marks and draft
/// replies to them, and returns their downloaded files.
pub async fn deleting_messages_updates_their_conversation_and_returns_blobs(store: &dyn Store) {
    let account = setup(store).await;
    let read = ["d1@pulse.example", "d2@pulse.example", "d3@pulse.example"]
        .into_iter()
        .zip([1_000, 2_000, 3_000])
        .map(|(id, at)| incoming(id, "anna@pulse.example", &[OWNER], at))
        .map(|mut message| {
            message.location = Some(MessageLocation {
                folder: "INBOX".into(),
                uidvalidity: 1,
                uid: u32::try_from(message.date.as_millis() / 1_000).unwrap(),
            });
            message
        });
    let first = store
        .ingest(&batch(&account, read.collect(), None))
        .await
        .unwrap();
    let chat = first.conversations[0];
    store.mark_read(chat).await.unwrap();
    let mut unread = incoming("d4@pulse.example", "anna@pulse.example", &[OWNER], 4_000);
    unread.attachments = vec![AttachmentMeta {
        part_path: "2".into(),
        file_name: "plan.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 3,
    }];
    let newest = store
        .ingest(&batch(&account, vec![unread], None))
        .await
        .unwrap()
        .inserted[0];
    let attachment = store.message(newest).await.unwrap().attachments[0].id;
    let blob = BlobId::new();
    store
        .set_attachment_blob(
            attachment,
            Some(DownloadedBlob { blob, bytes: 3 }),
            Timestamp::from_millis(5_000),
        )
        .await
        .unwrap();
    let mut reply = draft(&account, chat, "About that", 0);
    reply.reply_to = Some(newest);
    store.save_draft(&reply).await.unwrap();
    assert_eq!(store.conversation(chat).await.unwrap().unread_count, 1);

    let third = first.inserted[2];
    let blobs = store.delete_messages(&[newest, third]).await.unwrap();

    assert_eq!(blobs, vec![blob]);
    let conversation = store.conversation(chat).await.unwrap();
    assert_eq!(conversation.unread_count, 0);
    assert_eq!(conversation.stats.message_count, 2);
    assert_eq!(
        conversation.last_message_at,
        Some(Timestamp::from_millis(2_000))
    );
    let page = store.messages_page(chat, None, 10).await.unwrap();
    assert_eq!(page.len(), 2);
    assert!(matches!(
        store.message(newest).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.attachment(attachment).await,
        Err(CoreError::NotFound(_))
    ));
    let queued_uids: Vec<u32> = store
        .seen_to_push(account.id)
        .await
        .unwrap()
        .into_iter()
        .map(|location| location.uid)
        .collect();
    assert_eq!(
        queued_uids,
        vec![1, 2],
        "the deleted message's mark is gone"
    );
    assert_eq!(store.draft(chat).await.unwrap().unwrap().reply_to, None);
    let list = store
        .chat_list(&ChatListQuery::new(conversation.category))
        .await
        .unwrap();
    assert!(list.iter().any(|row| row.conversation_id == chat));

    let emptied = store
        .delete_messages(&[first.inserted[0], first.inserted[1], MessageId::new()])
        .await
        .unwrap();
    assert!(emptied.is_empty());
    let conversation = store.conversation(chat).await.unwrap();
    assert_eq!(conversation.stats.message_count, 0);
    assert_eq!(conversation.last_message_at, None);
}

/// A message whose job is `Sending` or `Uncertain` may be out: deleting
/// it is refused and deletes nothing. A `Failed` job's message goes with
/// its job, whose MIME blob is returned.
pub async fn deleting_a_message_whose_send_may_be_out_is_refused(store: &dyn Store) {
    let account = setup(store).await;
    let mut sending = queued(store, &account, "o1@pulse.example", 1_000).await;
    sending.start_sending().unwrap();
    store.save_job(&sending, OutboxState::Queued).await.unwrap();
    let mut uncertain = queued(store, &account, "o2@pulse.example", 2_000).await;
    uncertain.start_sending().unwrap();
    store
        .save_job(&uncertain, OutboxState::Queued)
        .await
        .unwrap();
    uncertain
        .record_outcome(
            SendOutcome::Unknown("reset".into()),
            Timestamp::from_millis(2_500),
            ProviderKind::Generic,
        )
        .unwrap();
    store
        .save_job(&uncertain, OutboxState::Sending)
        .await
        .unwrap();
    let mut failed = queued(store, &account, "o3@pulse.example", 3_000).await;
    failed.start_sending().unwrap();
    store.save_job(&failed, OutboxState::Queued).await.unwrap();
    failed
        .record_outcome(
            SendOutcome::Permanent("refused".into()),
            Timestamp::from_millis(3_500),
            ProviderKind::Generic,
        )
        .unwrap();
    store.save_job(&failed, OutboxState::Sending).await.unwrap();

    for blocked in [&sending, &uncertain] {
        let result = store
            .delete_messages(&[failed.message_id, blocked.message_id])
            .await;
        assert!(
            matches!(result, Err(CoreError::Validation(_))),
            "{result:?}"
        );
    }
    for kept in [&sending, &uncertain, &failed] {
        assert!(store.message(kept.message_id).await.is_ok());
    }

    let blobs = store.delete_messages(&[failed.message_id]).await.unwrap();

    assert_eq!(blobs, vec![failed.mime_blob]);
    assert!(matches!(
        store.outbox_job(failed.id).await,
        Err(CoreError::NotFound(_))
    ));
}
