//! Mail deleted or moved by another program (ADR 0019).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::CoreEvent;
use pulse_core::model::{Category, Draft, FolderRole, MessageFlags, ProviderKind};
use pulse_core::ports::{ConversationRepo, DraftRepo, MarkRepo, MessageRepo, WorkerControl};
use pulse_core::testing::FakeMimeCodec;
use pulse_core::testing::fixtures::OWNER;
use pulse_core::views::ChatListQuery;
use pulse_sync::Supervisor;
use support::{DAY, Harness, PEER, START, eventually, run_for};

/// A mailbox with a Trash, a Junk and the folder "Work", `count` messages
/// from Anna in INBOX, all synced.
async fn synced(provider: ProviderKind, count: u32) -> (Harness, Arc<Supervisor>) {
    let h = Harness::new(provider).await;
    for (name, role) in [
        ("Trash", Some(FolderRole::Trash)),
        ("Junk", Some(FolderRole::Junk)),
        ("Work", None),
    ] {
        h.server.add_folder(OWNER, name, role);
    }
    for n in 1..=count {
        h.deliver("INBOX", &id(n), DAY);
    }
    let workers = h.start().await;
    let all = usize::try_from(count).unwrap();
    eventually("all stored", || async { h.messages().len() == all }).await;
    run_for(Duration::from_secs(5)).await;
    (h, workers)
}

fn id(n: u32) -> String {
    format!("m{n}@pulse.example")
}

/// Another program moves message `n` out of INBOX.
fn move_to(h: &Harness, n: u32, folder: &str) -> u32 {
    let raw = FakeMimeCodec::mail(&id(n), PEER, &[OWNER], START.as_millis());
    let uid = h.deliver_raw(folder, raw, DAY);
    h.server.expunge(OWNER, "INBOX", n);
    uid
}

#[tokio::test(start_paused = true)]
async fn mail_moved_to_trash_elsewhere_leaves_pulse() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    let mut events = h.events.subscribe();
    move_to(&h, 1, "Trash");
    eventually("the message gone", || async { h.ids() == [id(2)] }).await;
    let mut told = false;
    while let Some(event) = events.try_recv() {
        told |= matches!(event, CoreEvent::MessagesChanged { .. });
    }
    assert!(told, "the open chat is told");

    move_to(&h, 2, "Junk");
    eventually("the chat gone", || async {
        let query = ChatListQuery::new(Category::Chat);
        h.messages().is_empty() && h.store.chat_list(&query).await.unwrap().is_empty()
    })
    .await;
    workers.shutdown().await;
}

/// Deleted for good, also while Pulse was closed.
#[tokio::test(start_paused = true)]
async fn mail_expunged_while_pulse_was_closed_leaves_too() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    workers.stop_account(h.account.id).await.unwrap();
    h.server.expunge(OWNER, "INBOX", 1);
    workers.start_account(h.account.id).await.unwrap();
    eventually("the message gone", || async { h.ids() == [id(2)] }).await;
    workers.shutdown().await;
}

/// Filing a message is not deleting it. Its new place is remembered: its
/// files are fetched from there.
#[tokio::test(start_paused = true)]
async fn mail_filed_in_another_folder_stays() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    let uid = move_to(&h, 1, "Work");
    let filed = h.messages()[0].id;
    eventually("the new place", || async {
        let places = h.store.message_locations(filed).await.unwrap();
        places.len() == 1 && (places[0].folder.as_str(), places[0].uid) == ("Work", uid)
    })
    .await;
    assert_eq!(h.messages().len(), 2);
    workers.shutdown().await;
}

/// The star taken off or put on, then filed: common on a phone, between two
/// looks of Pulse. The folder is not synced, so the flags are read on the way.
#[tokio::test(start_paused = true)]
async fn a_message_filed_elsewhere_brings_its_flags() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    let (done, kept) = (h.messages()[0].id, h.messages()[1].id);
    h.store.set_starred(done, true).await.unwrap();
    workers.sync_now(Some(h.account.id));
    eventually("the star there", || async {
        let flags = h.server.flags_of(OWNER, "INBOX", 1);
        flags.is_some_and(|flags| flags.flagged)
    })
    .await;

    let mut events = h.events.subscribe();
    let raw = FakeMimeCodec::mail(&id(2), PEER, &[OWNER], START.as_millis());
    let flagged = MessageFlags {
        flagged: true,
        ..MessageFlags::default()
    };
    let received = Some(START);
    h.server
        .deliver_with_flags(OWNER, "Work", &raw, received, flagged)
        .unwrap();
    h.server.expunge(OWNER, "INBOX", 2);
    move_to(&h, 1, "Work");

    eventually("both followed", || async {
        let starred = |id| h.messages().iter().any(|m| m.id == id && m.starred);
        !starred(done) && starred(kept)
    })
    .await;
    let mut told = false;
    while let Some(event) = events.try_recv() {
        told |= matches!(event, CoreEvent::MessagesChanged { .. });
    }
    assert!(told, "the open chat is told");
    workers.shutdown().await;
}

/// A folder that refuses the search may hold the message.
#[tokio::test(start_paused = true)]
async fn mail_stays_while_a_folder_does_not_answer() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    h.server.refuse_search(OWNER, "Work");
    h.server.expunge(OWNER, "INBOX", 1);
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.messages().len(), 2);
    workers.shutdown().await;
}

/// Gmail hides older mail from IMAP when the user limits its folders: mail
/// found nowhere is not mail deleted.
#[tokio::test(start_paused = true)]
async fn at_gmail_only_trash_and_junk_prove_a_deletion() {
    let (h, workers) = synced(ProviderKind::Gmail, 2).await;
    h.server.expunge(OWNER, "INBOX", 1);
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.messages().len(), 2);
    move_to(&h, 2, "Trash");
    eventually("the message gone", || async { h.ids() == [id(1)] }).await;
    workers.shutdown().await;
}

/// A large clean-up takes several passes, one right after the other.
#[tokio::test(start_paused = true)]
async fn a_large_clean_up_is_followed_to_its_end() {
    let (h, workers) = synced(ProviderKind::Generic, 120).await;
    for n in 1..=119 {
        h.server.expunge(OWNER, "INBOX", n);
    }
    eventually("one left", || async { h.ids() == [id(120)] }).await;
    workers.shutdown().await;
}

/// The user is writing there: the chat and the draft stay.
#[tokio::test(start_paused = true)]
async fn an_emptied_chat_with_a_draft_stays() {
    let (h, workers) = synced(ProviderKind::Generic, 1).await;
    let chat = h.messages()[0].conversation_id;
    let draft = Draft {
        conversation_id: chat,
        account_id: h.account.id,
        body_text: "Half a thought".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: Vec::new(),
        updated_at: START,
        from: None,
        to: None,
        unsigned: false,
    };
    h.store.save_draft(&draft).await.unwrap();
    move_to(&h, 1, "Trash");
    eventually("the message gone", || async { h.messages().is_empty() }).await;
    assert!(h.store.conversation(chat).await.is_ok());
    assert!(h.store.draft(chat).await.unwrap().is_some());
    workers.shutdown().await;
}

/// Deleted from INBOX, but a copy was filed first: the copy counts.
#[tokio::test(start_paused = true)]
async fn a_copy_kept_in_another_folder_wins_over_trash() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    let raw = FakeMimeCodec::mail(&id(1), PEER, &[OWNER], START.as_millis());
    h.deliver_raw("Work", raw, DAY);
    move_to(&h, 1, "Trash");
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.messages().len(), 2);
    workers.shutdown().await;
}

/// The folder was made after Pulse connected.
#[tokio::test(start_paused = true)]
async fn mail_filed_in_a_new_folder_stays() {
    let (h, workers) = synced(ProviderKind::Generic, 2).await;
    h.server.add_folder(OWNER, "Projects", None);
    move_to(&h, 1, "Projects");
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.messages().len(), 2);
    workers.shutdown().await;
}

/// Without a message to try the search on, "found nowhere" proves nothing.
#[tokio::test(start_paused = true)]
async fn the_last_message_found_nowhere_stays() {
    let (h, workers) = synced(ProviderKind::Generic, 1).await;
    h.server.expunge(OWNER, "INBOX", 1);
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.messages().len(), 1);
    workers.shutdown().await;
}
