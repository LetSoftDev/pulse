//! Draft and cancel cases of the [`Store`] contract (ADR 0009, spec §2.3).

use super::setup;
use crate::model::{
    Account, Draft, DraftAttachment, FiledMessage, MessageStatus, OutboxJob, OutboxState,
    ProviderKind, SendOutcome,
};
use crate::ports::{QueuedSend, Store, Typed};
use crate::testing::delete_whole;
use crate::testing::fixtures::{OWNER, account_at, incoming, mailbox};
use crate::{BlobId, ConversationId, CoreError, Timestamp};

/// Queues a message from the owner to Anna and returns its job.
pub(super) async fn queued(store: &dyn Store, account: &Account, id: &str, at: i64) -> OutboxJob {
    let message = incoming(id, account.address.as_str(), &["anna@pulse.example"], at);
    store
        .enqueue(&QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(&account.own_addresses(), message),
            mime_blob: BlobId::new(),
            now: Timestamp::from_millis(at),
            due: Timestamp::from_millis(at),
            send_at: None,
            clears_draft: None,
            typed: None,
        })
        .await
        .unwrap()
}

pub(super) fn draft(
    account: &Account,
    conversation: ConversationId,
    text: &str,
    files: usize,
) -> Draft {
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
        from: None,
        to: None,
        unsigned: false,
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

/// Cancelling a queued send removes the message and its job and stores
/// the draft in one step; the conversation forgets the message.
pub async fn cancel_turns_a_queued_send_into_a_draft(store: &dyn Store) {
    let account = setup(store).await;
    let earlier = queued(store, &account, "c0@pulse.example", 1_000).await;
    let job = queued(store, &account, "c1@pulse.example", 2_000).await;
    let returned = draft(&account, job.conversation_id, "Body of c1", 1);

    let blob = store.cancel_job(job.id, Some(&returned)).await.unwrap();
    assert_eq!(blob, job.mime_blob);
    assert!(matches!(
        store.message(job.message_id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        store.outbox_job(job.id).await,
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(
        store.draft(job.conversation_id).await.unwrap(),
        Some(returned)
    );
    let conversation = store.conversation(job.conversation_id).await.unwrap();
    assert_eq!(conversation.stats.message_count, 1);
    assert_eq!(
        conversation.last_message_at,
        Some(Timestamp::from_millis(1_000))
    );
    assert_eq!(
        store.message(earlier.message_id).await.unwrap().status,
        MessageStatus::Sending
    );
    // The user has written there until the last of it is cancelled too.
    assert!(conversation.stats.user_sent);
    store.cancel_job(earlier.id, None).await.unwrap();
    let conversation = store.conversation(job.conversation_id).await.unwrap();
    assert!(!conversation.stats.user_sent);
}

/// Only `Queued` and `Failed` jobs can be cancelled: while `Sending` or
/// `Uncertain` the mail may be out, and the job is its only record.
pub async fn cancel_is_refused_while_the_mail_may_be_out(store: &dyn Store) {
    let account = setup(store).await;
    let mut sending = queued(store, &account, "s1@pulse.example", 1_000).await;
    sending.start_sending().unwrap();
    store.save_job(&sending, OutboxState::Queued).await.unwrap();
    let mut uncertain = queued(store, &account, "u1@pulse.example", 1_000).await;
    uncertain.start_sending().unwrap();
    store
        .save_job(&uncertain, OutboxState::Queued)
        .await
        .unwrap();
    uncertain
        .record_outcome(
            SendOutcome::Unknown("eof".into()),
            Timestamp::from_millis(2),
            ProviderKind::Generic,
        )
        .unwrap();
    store
        .save_job(&uncertain, OutboxState::Sending)
        .await
        .unwrap();

    for job in [&sending, &uncertain] {
        let returned = draft(&account, job.conversation_id, "text", 0);
        assert!(matches!(
            store.cancel_job(job.id, Some(&returned)).await,
            Err(CoreError::Validation(_))
        ));
        assert!(store.outbox_job(job.id).await.is_ok());
        assert_eq!(store.draft(job.conversation_id).await.unwrap(), None);
    }
}

/// Sending a draft deletes it with the enqueue.
pub async fn enqueue_can_clear_the_draft(store: &dyn Store) {
    let account = setup(store).await;
    let chat = store
        .open_direct(
            account.id,
            &mailbox("anna@pulse.example", None),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let saved = draft(&account, chat.id, "to send", 1);
    store.save_draft(&saved).await.unwrap();
    let enqueue = |id: &str, revision: Option<Timestamp>| QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(
            &account.own_addresses(),
            incoming(id, OWNER, &["anna@pulse.example"], 3_000),
        ),
        mime_blob: BlobId::new(),
        now: Timestamp::from_millis(3_000),
        due: Timestamp::from_millis(3_000),
        send_at: None,
        clears_draft: revision,
        typed: None,
    };
    // Made from an older revision: the user saved since, the draft stays.
    store
        .enqueue(&enqueue(
            "d0@pulse.example",
            Some(Timestamp::from_millis(1)),
        ))
        .await
        .unwrap();
    assert_eq!(store.draft(chat.id).await.unwrap(), Some(saved.clone()));
    let job = store
        .enqueue(&enqueue("d1@pulse.example", Some(saved.updated_at)))
        .await
        .unwrap();
    assert_eq!(job.conversation_id, chat.id);
    assert_eq!(store.draft(chat.id).await.unwrap(), None);
}

/// Cancelling into a conversation that has a draft keeps that text first
/// and adds the returned one; a draft that replied to the cancelled
/// message no longer does.
pub async fn cancel_merges_into_the_draft_already_there(store: &dyn Store) {
    let account = setup(store).await;
    let job = queued(store, &account, "m1@pulse.example", 1_000).await;
    let mut typing = draft(&account, job.conversation_id, "Typing", 1);
    typing.reply_to = Some(job.message_id);
    store.save_draft(&typing).await.unwrap();
    let mut returned = draft(&account, job.conversation_id, "Sent text", 1);
    returned.bcc = vec![mailbox("dana@pulse.example", None)];

    store.cancel_job(job.id, Some(&returned)).await.unwrap();
    let merged = store.draft(job.conversation_id).await.unwrap().unwrap();
    assert_eq!(merged.body_text, "Typing\n\nSent text");
    assert_eq!(merged.reply_to, None);
    assert_eq!(merged.bcc, returned.bcc);
    assert_eq!(
        merged.attachments,
        [typing.attachments.clone(), returned.attachments.clone()].concat()
    );
}

/// Taking a message back returns the text as the user typed it, not as it
/// was read back from the MIME, and the message they chose to answer,
/// unless the draft already there answers another one.
pub async fn cancel_returns_what_was_typed(store: &dyn Store) {
    let account = setup(store).await;
    let first = queued(store, &account, "first@pulse.example", 1_000).await;
    let other = queued(store, &account, "other@pulse.example", 2_000).await;
    let reply = |id: &str, at: i64| {
        let to = &["anna@pulse.example"];
        QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(
                &account.own_addresses(),
                incoming(id, account.address.as_str(), to, at),
            ),
            mime_blob: BlobId::new(),
            now: Timestamp::from_millis(at),
            due: Timestamp::from_millis(at),
            send_at: None,
            clears_draft: None,
            typed: Some(Typed {
                text: "Yes\n> all of it".into(),
                reply_to: Some(first.message_id),
                unsigned: false,
            }),
        }
    };
    let chat = first.conversation_id;
    let returned = draft(&account, chat, "Yes", 0);

    let sent = reply("r1@pulse.example", 3_000);
    let job = store.enqueue(&sent).await.unwrap();
    store.cancel_job(job.id, Some(&returned)).await.unwrap();
    let back = store.draft(chat).await.unwrap().unwrap();
    assert_eq!(back.body_text, "Yes\n> all of it");
    assert_eq!(back.reply_to, Some(first.message_id));

    let mut typing = draft(&account, chat, "Typing", 0);
    typing.reply_to = Some(other.message_id);
    store.save_draft(&typing).await.unwrap();
    let job = store
        .enqueue(&reply("r2@pulse.example", 4_000))
        .await
        .unwrap();
    store.cancel_job(job.id, Some(&returned)).await.unwrap();
    let merged = store.draft(chat).await.unwrap().unwrap();
    assert_eq!(merged.reply_to, Some(other.message_id));
    store.delete_draft(chat).await.unwrap();

    // The message answered is itself taken back: before the reply was
    // queued, or after.
    let queued_before = reply("r3@pulse.example", 5_000);
    let before = store.enqueue(&queued_before).await.unwrap();
    store.cancel_job(first.id, Some(&returned)).await.unwrap();
    let queued_after = reply("r4@pulse.example", 6_000);
    let after = store.enqueue(&queued_after).await.unwrap();
    for job in [before, after] {
        store.delete_draft(chat).await.unwrap();
        store.cancel_job(job.id, Some(&returned)).await.unwrap();
        let back = store.draft(chat).await.unwrap().unwrap();
        assert_eq!(back.reply_to, None);
    }
}

/// An account with an attempt in flight cannot be deleted; its draft
/// blobs are returned with the others once it can.
pub async fn delete_account_waits_for_sending_and_returns_draft_blobs(store: &dyn Store) {
    let account = setup(store).await;
    let mut job = queued(store, &account, "w1@pulse.example", 1_000).await;
    let saved = draft(&account, job.conversation_id, "later", 1);
    store.save_draft(&saved).await.unwrap();
    job.start_sending().unwrap();
    store.save_job(&job, OutboxState::Queued).await.unwrap();
    assert!(matches!(
        delete_whole(store, account.id, 2).await,
        Err(CoreError::Validation(_))
    ));
    job.release(Timestamp::from_millis(9_000), "offline".into())
        .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();
    let blobs = delete_whole(store, account.id, 2).await.unwrap();
    assert!(blobs.contains(&saved.attachments[0].blob));
    assert!(blobs.contains(&job.mime_blob));
}
