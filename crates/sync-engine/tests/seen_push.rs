//! Read marks made in Pulse reach the server (`\Seen`), also after an
//! outage or a restart.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::{AccountActivity, ProviderKind};
use pulse_core::ports::{ConversationRepo, SyncStateRepo, WorkerControl};
use pulse_core::testing::fixtures::OWNER;
use support::{DAY, Harness, eventually, run_for};

fn seen_on_server(h: &Harness, uid: u32) -> bool {
    h.server
        .flags_of(OWNER, "INBOX", uid)
        .is_some_and(|flags| flags.seen)
}

async fn mark_read(h: &Harness) {
    let chat = h.messages()[0].conversation_id;
    assert_eq!(h.store.mark_read(chat).await.unwrap().len(), 1);
}

async fn nothing_queued(h: &Harness) -> bool {
    h.store.seen_to_push(h.account.id).await.unwrap().is_empty()
}

#[tokio::test(start_paused = true)]
async fn read_marks_reach_the_server() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;

    mark_read(&h).await;
    workers.sync_now(Some(h.account.id));

    eventually("seen on the server", || async { seen_on_server(&h, uid) }).await;
    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_read_mark_made_offline_is_pushed_after_reconnecting() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.server.set_offline(true);
    eventually("offline", || async {
        workers.activity(h.account.id) == AccountActivity::Offline
    })
    .await;

    mark_read(&h).await;
    workers.sync_now(Some(h.account.id));
    run_for(Duration::from_secs(60)).await;
    assert!(!seen_on_server(&h, uid));
    assert!(!nothing_queued(&h).await, "the mark waits");

    h.server.set_offline(false);
    workers.sync_now(Some(h.account.id));
    eventually("seen on the server", || async { seen_on_server(&h, uid) }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_read_mark_survives_a_restart() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let first = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    first.shutdown().await;

    mark_read(&h).await;
    let second = h.start().await;

    eventually("seen on the server", || async { seen_on_server(&h, uid) }).await;
    second.shutdown().await;
}

/// A mark queued for a UIDVALIDITY the folder no longer has is dropped
/// without an error, and never applied to whatever the old UID now names
/// (here another message: the read one was expunged before the reset).
#[tokio::test(start_paused = true)]
async fn a_stale_read_mark_is_dropped() {
    let h = Harness::new(ProviderKind::Generic).await;
    let old = h.deliver("INBOX", "m1@pulse.example", DAY);
    let first = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    first.shutdown().await;
    mark_read(&h).await;
    h.server.expunge(OWNER, "INBOX", old);
    h.deliver("INBOX", "m2@pulse.example", DAY);
    h.server.reset_uidvalidity(OWNER, "INBOX");
    let uid = old;

    let second = h.start().await;

    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    eventually("idle", || async {
        second.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert!(!seen_on_server(&h, uid), "the old UID is not marked");
    second.shutdown().await;
}

/// A folder rebuilt on the server (new UIDVALIDITY) drops the queued
/// mark of its old UID; the message, read here, is found again unread
/// at its new UID and marked there.
#[tokio::test(start_paused = true)]
async fn a_read_mark_survives_a_uidvalidity_reset() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let first = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    first.shutdown().await;
    mark_read(&h).await;
    h.server.reset_uidvalidity(OWNER, "INBOX");

    let second = h.start().await;

    eventually("seen at its new UID", || async { seen_on_server(&h, uid) }).await;
    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    second.shutdown().await;
}
