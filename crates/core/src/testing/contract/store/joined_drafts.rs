//! What the user writes, when addresses are joined or separated (ADR 0036):
//! cases of the [`Store`] contract about drafts and the outbox.

use super::drafts::draft;
use super::joined_addresses::{HOME, WORK, chat_of, is_gone, join, letter, sent, separate, stored};
use super::outbox::start;
use super::setup;
use crate::model::{FiledMessage, OutboxState, ProviderKind, SendOutcome};
use crate::ports::{QueuedSend, Store};
use crate::testing::fixtures::{addr, mailbox};
use crate::{BlobId, Timestamp};

/// A draft goes to whom it would have gone, wherever its chat goes.
pub async fn a_draft_keeps_its_receiver(store: &dyn Store) {
    let account = setup(store).await;
    let mail = vec![letter("w", WORK, 1_000), letter("h", HOME, 2_000)];
    let ids = stored(store, &account, mail).await;
    let (work, home) = (chat_of(store, ids[0]).await, chat_of(store, ids[1]).await);
    let text = draft(&account, work, "about the report", 1);
    store.save_draft(&text).await.unwrap();
    join(store, WORK, HOME).await;
    // Her newest letter came from home.
    let kept = store.draft(work).await.unwrap().unwrap();
    assert_eq!(kept.to, Some(addr(WORK)));

    let mut answer = draft(&account, work, "see you at home", 1);
    answer.reply_to = Some(ids[1]);
    store.save_draft(&answer).await.unwrap();
    separate(store, HOME).await;
    assert_eq!(store.draft(work).await.unwrap(), None);
    let home_now = chat_of(store, ids[1]).await;
    assert_ne!(home_now, home);
    let moved = store.draft(home_now).await.unwrap().unwrap();
    assert_eq!(moved.body_text, "see you at home");
    assert_eq!((moved.reply_to, moved.to), (Some(ids[1]), Some(addr(HOME))));
    assert_eq!(moved.attachments, answer.attachments);

    let both = draft(&account, work, "first", 0);
    store.save_draft(&both).await.unwrap();
    join(store, WORK, HOME).await;
    let merged = store.draft(work).await.unwrap().unwrap();
    assert_eq!(merged.body_text, "first\n\nsee you at home");
    // The answer goes to who wrote the message, not where the first went.
    assert_eq!(
        (merged.reply_to, merged.to),
        (Some(ids[1]), Some(addr(HOME)))
    );
}

/// A chat that was opened, without mail: its draft goes along.
pub async fn an_empty_chat_is_joined(store: &dyn Store) {
    let account = setup(store).await;
    let ids = stored(store, &account, vec![letter("w", WORK, 1_000)]).await;
    let now = Timestamp::from_millis(2_000);
    let peer = mailbox(HOME, None);
    let home = store.open_direct(account.id, &peer, now).await.unwrap().id;
    let text = draft(&account, home, "hello", 0);
    store.save_draft(&text).await.unwrap();
    join(store, WORK, HOME).await;
    assert!(is_gone(store, home).await);
    let work = chat_of(store, ids[0]).await;
    let moved = store.draft(work).await.unwrap().unwrap();
    assert_eq!(
        (moved.body_text.as_str(), moved.to),
        ("hello", Some(addr(HOME)))
    );

    separate(store, HOME).await;
    assert_eq!(store.draft(work).await.unwrap(), None);
    let home = store.open_direct(account.id, &peer, now).await.unwrap().id;
    assert!(store.draft(home).await.unwrap().is_some());
}

/// A message on its way keeps its job.
pub async fn a_job_moves_with_its_joined_message(store: &dyn Store) {
    let account = setup(store).await;
    let ids = stored(store, &account, vec![letter("w", WORK, 1_000)]).await;
    let now = Timestamp::from_millis(2_000);
    let send = QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(&account.own_addresses(), sent("h", HOME, 2_000)),
        mime_blob: BlobId::new(),
        now,
        due: now,
        send_at: None,
        clears_draft: None,
        typed: None,
    };
    let job = store.enqueue(&send).await.unwrap();
    join(store, WORK, HOME).await;
    let work = chat_of(store, ids[0]).await;
    let chat_of_job = store.outbox_job(job.id).await.unwrap().conversation_id;
    assert_eq!(chat_of_job, work);
    separate(store, HOME).await;
    let moved = store.outbox_job(job.id).await.unwrap().conversation_id;
    assert_ne!(moved, work);
    assert_eq!(moved, chat_of(store, job.message_id).await);
}

/// The worker holds the job while the message moves: that it went out is
/// still stored, and counts for the chat it is in now.
pub async fn a_scheduled_message_moves_while_it_goes_out(store: &dyn Store) {
    let account = setup(store).await;
    let ids = stored(store, &account, vec![letter("w", WORK, 1_000)]).await;
    let (now, later) = (Timestamp::from_millis(2_000), Timestamp::from_millis(9_000));
    for (id, joins) in [("h1", true), ("h2", false)] {
        let send = QueuedSend {
            account_id: account.id,
            message: FiledMessage::new(&account.own_addresses(), sent(id, HOME, 2_000)),
            mime_blob: BlobId::new(),
            now,
            due: later,
            send_at: Some(later),
            clears_draft: None,
            typed: None,
        };
        let mut job = store.enqueue(&send).await.unwrap();
        start(store, &mut job).await;
        if joins {
            join(store, WORK, HOME).await;
        } else {
            separate(store, HOME).await;
        }
        job.record_outcome(SendOutcome::Accepted, later, ProviderKind::Generic)
            .unwrap();
        store.save_job(&job, OutboxState::Sending).await.unwrap();
        let state = store.outbox_job(job.id).await.unwrap().state;
        assert_eq!(state, OutboxState::Accepted);
        let chat = store
            .conversation(chat_of(store, job.message_id).await)
            .await;
        assert_eq!(chat.unwrap().last_message_at, Some(later));
    }
    let work = store
        .conversation(chat_of(store, ids[0]).await)
        .await
        .unwrap();
    assert_eq!(work.last_message_at, Some(Timestamp::from_millis(1_000)));
}
