//! Messages the server refuses to send (spec §4 "poison messages"): which
//! are blamed, which are kept for later, and how a server withholding a
//! folder's mail is told apart from a message at fault.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::{AccountActivity, ProviderKind, UnreadableMessage, UnreadableReason};
use pulse_core::ports::{SyncStateRepo, WorkerControl};
use pulse_core::testing::fixtures::OWNER;
use support::{DAY, Harness, eventually, run_for};

/// A server that refuses every message fetch but still serves flags
/// (throttled, over quota) is in trouble, not its messages: nothing is
/// recorded as refused, the session is not dropped after each refusal,
/// and the mail comes once the server serves it again (review I-1).
#[tokio::test(start_paused = true)]
async fn a_server_refusing_message_data_records_nothing() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    h.server.set_body_refusal(OWNER, "INBOX", true);
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    assert_eq!(h.server.connections(), 1, "a refusal kept the session");
    run_for(Duration::from_secs(600)).await;
    assert!(h.messages().is_empty());
    assert_eq!(
        h.store.unreadable_messages(h.account.id).await.unwrap(),
        Vec::new()
    );
    h.server.set_body_refusal(OWNER, "INBOX", false);
    workers.sync_now(Some(h.account.id));
    eventually("all stored", || async { h.messages().len() == 4 }).await;
    workers.shutdown().await;
}

/// One new message the server refuses with a plain `NO`, alone in its
/// range, is still isolated: the messages below it show the server
/// serves the folder.
#[tokio::test(start_paused = true)]
async fn a_lone_refused_message_is_still_isolated() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=3 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("synced", || async { h.messages().len() == 3 }).await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    let poison = h.deliver("INBOX", "m4@pulse.example", Duration::ZERO);
    h.server.deny_fetch(OWNER, "INBOX", poison);
    workers.sync_now(Some(h.account.id));
    eventually("recorded", || async {
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .iter()
            .any(|u| u.location.uid == poison && u.reason == UnreadableReason::RefusedByServer)
    })
    .await;
    assert_eq!(h.messages().len(), 3);
    workers.shutdown().await;
}

fn recorded_as(records: &[UnreadableMessage], uid: u32, reason: UnreadableReason) -> bool {
    records
        .iter()
        .any(|u| u.location.uid == uid && u.reason == reason)
}

/// A refused new message whose neighbours below were moved away is still
/// isolated: the proof looks further down the folder for a message the
/// server serves (re-review of I-1).
#[tokio::test(start_paused = true)]
async fn a_refused_message_far_above_the_rest_is_still_isolated() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=18 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("synced", || async { h.messages().len() == 18 }).await;
    for uid in 2..=18 {
        h.server.expunge(OWNER, "INBOX", uid);
    }
    let poison = h.deliver("INBOX", "m19@pulse.example", Duration::ZERO);
    h.server.deny_fetch(OWNER, "INBOX", poison);
    workers.sync_now(Some(h.account.id));
    eventually("recorded", || async {
        let records = h.store.unreadable_messages(h.account.id).await.unwrap();
        recorded_as(&records, poison, UnreadableReason::RefusedByServer)
    })
    .await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    workers.shutdown().await;
}

/// A folder's only message, refused: nothing can show whether the server
/// or the message is at fault. It is recorded as unavailable (never
/// final), the folder moves past it, and later mail is synced (re-review
/// of I-1).
#[tokio::test(start_paused = true)]
async fn a_folders_only_message_refused_does_not_stall_it() {
    let h = Harness::new(ProviderKind::Generic).await;
    let poison = h.deliver("INBOX", "m1@pulse.example", DAY);
    h.server.deny_fetch(OWNER, "INBOX", poison);
    let workers = h.start().await;
    eventually("recorded", || async {
        let records = h.store.unreadable_messages(h.account.id).await.unwrap();
        recorded_as(&records, poison, UnreadableReason::Unavailable)
    })
    .await;
    let records = h.store.unreadable_messages(h.account.id).await.unwrap();
    assert!(!records[0].arrived, "found in history: {records:?}");
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.deliver("INBOX", "m2@pulse.example", Duration::ZERO);
    eventually("later mail", || async { h.ids() == ["m2@pulse.example"] }).await;
    workers.shutdown().await;
}

/// A message kept for later is tried again for as long as it takes, at
/// least hourly and without using up tries, and stored once the server
/// serves it (re-review of I-1).
#[tokio::test(start_paused = true)]
async fn a_message_kept_for_later_comes_when_the_server_serves_it() {
    let h = Harness::new(ProviderKind::Generic).await;
    let poison = h.deliver("INBOX", "m1@pulse.example", DAY);
    h.server.deny_fetch(OWNER, "INBOX", poison);
    let workers = h.start().await;
    eventually("recorded", || async {
        let records = h.store.unreadable_messages(h.account.id).await.unwrap();
        recorded_as(&records, poison, UnreadableReason::Unavailable)
    })
    .await;
    run_for(Duration::from_secs(5 * 24 * 60 * 60)).await;
    let records = h.store.unreadable_messages(h.account.id).await.unwrap();
    assert_eq!(records[0].attempts, 0, "no try used up: {records:?}");
    let next = records[0].next_retry_at.expect("never final");
    let hour = Duration::from_secs(60 * 60);
    assert!(
        next <= h.clock.now_for_tests().plus(hour),
        "asked hourly: {records:?}"
    );
    h.server.allow_fetch(OWNER, "INBOX", poison);
    run_for(Duration::from_secs(2 * 60 * 60)).await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    assert!(
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .is_empty()
    );
    workers.shutdown().await;
}

/// The server withholding one folder's mail (Sent, synced before INBOX)
/// ends only that folder's pass: INBOX is synced and watched, nothing is
/// recorded, and Sent catches up once the server serves it (re-review of
/// I-1).
#[tokio::test(start_paused = true)]
async fn a_folder_the_server_withholds_does_not_stop_the_others() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.deliver("Sent", "s1@pulse.example", DAY);
    h.deliver("Sent", "s2@pulse.example", DAY);
    let workers = h.start().await;
    eventually("sent synced", || async { h.messages().len() == 2 }).await;
    h.server.set_body_refusal(OWNER, "Sent", true);
    h.deliver("Sent", "s3@pulse.example", Duration::ZERO);
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    workers.sync_now(Some(h.account.id));
    eventually("inbox synced", || async {
        h.ids().contains(&"m1@pulse.example".to_owned())
    })
    .await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert!(!h.ids().contains(&"s3@pulse.example".to_owned()));
    assert!(
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .is_empty()
    );
    h.server.set_body_refusal(OWNER, "Sent", false);
    workers.sync_now(Some(h.account.id));
    eventually("sent caught up", || async {
        h.ids().contains(&"s3@pulse.example".to_owned())
    })
    .await;
    workers.shutdown().await;
}

/// A refused first message (UID 1, fetched last by the backfill) is
/// isolated by the messages above it (re-review of I-1).
#[tokio::test(start_paused = true)]
async fn a_refused_first_message_is_isolated_by_the_mail_above_it() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    h.server.deny_fetch(OWNER, "INBOX", 1);
    let workers = h.start().await;
    eventually("recorded", || async {
        let records = h.store.unreadable_messages(h.account.id).await.unwrap();
        recorded_as(&records, 1, UnreadableReason::RefusedByServer)
    })
    .await;
    assert_eq!(h.messages().len(), 3);
    workers.shutdown().await;
}

/// An inbox-zero INBOX: new mail the server refuses during a short outage
/// has no other message to prove the server works, so it is recorded
/// `Unavailable`. Once the server serves it again it must come within
/// minutes, not hours, even while the worker waits in a long IDLE.
#[tokio::test(start_paused = true)]
async fn mail_held_back_by_a_short_outage_comes_within_minutes() {
    let mut settings = support::settings();
    settings.idle_wait = Duration::from_secs(29 * 60);
    let h = Harness::with_settings(ProviderKind::Generic, settings).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    let uid = h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    h.server.deny_fetch(OWNER, "INBOX", uid);
    workers.sync_now(Some(h.account.id));
    eventually("recorded", || async {
        let records = h.store.unreadable_messages(h.account.id).await.unwrap();
        recorded_as(&records, uid, UnreadableReason::Unavailable)
    })
    .await;
    let records = h.store.unreadable_messages(h.account.id).await.unwrap();
    assert!(records[0].arrived, "found among new mail: {records:?}");
    h.server.allow_fetch(OWNER, "INBOX", uid);
    run_for(Duration::from_secs(5 * 60)).await;
    assert_eq!(h.ids(), ["m1@pulse.example"]);
    workers.shutdown().await;
}

/// A message refused during backfill and fetched later is history: it
/// does not notify. One that arrived during an outage does.
#[tokio::test(start_paused = true)]
async fn late_mail_notifies_only_if_it_arrived() {
    let h = Harness::new(ProviderKind::Generic).await;
    let old = h.deliver("INBOX", "old@pulse.example", DAY);
    h.server.deny_fetch(OWNER, "INBOX", old);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    let new = h.deliver("INBOX", "new@pulse.example", Duration::ZERO);
    h.server.deny_fetch(OWNER, "INBOX", new);
    workers.sync_now(Some(h.account.id));
    eventually("both recorded", || async {
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .len()
            == 2
    })
    .await;
    h.server.allow_fetch(OWNER, "INBOX", old);
    h.server.allow_fetch(OWNER, "INBOX", new);
    run_for(Duration::from_secs(5 * 60)).await;
    eventually("both stored", || async { h.messages().len() == 2 }).await;
    let notices = h.notices.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    workers.shutdown().await;
}
