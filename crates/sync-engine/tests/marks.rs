//! Read marks and stars in both directions (ADR 0016, 0040): those made in
//! Pulse reach the server (`\Seen`, `\Flagged`), also after an outage or a
//! restart, and those another client changes reach Pulse.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::Secret;
use pulse_core::events::CoreEvent;
use pulse_core::model::{
    AccountActivity, Credentials, Flag, FlagChange, MessageFlags, ProviderKind,
};
use pulse_core::ports::{MailTransport, MarkRepo, MessageRepo, SyncStateRepo, WorkerControl};
use pulse_core::testing::FakeMimeCodec;
use pulse_core::testing::fixtures::{OWNER, batch};
use pulse_sync::SyncSettings;
use support::{DAY, Harness, PEER, START, eventually, run_for, settings};

fn seen_on_server(h: &Harness, uid: u32) -> bool {
    h.server
        .flags_of(OWNER, "INBOX", uid)
        .is_some_and(|flags| flags.seen)
}

/// Another client sets or removes a flag.
async fn other_client(h: &Harness, uid: u32, change: FlagChange) {
    let credentials = Credentials::Password(Secret::from("owner-pw".to_owned()));
    let mut session = h.server.connect(&h.account, &credentials).await.unwrap();
    let status = session.folder_status("INBOX").await.unwrap();
    session
        .store_flags("INBOX", status.uidvalidity, &[uid], change)
        .await
        .unwrap();
}

async fn mark_read(h: &Harness) {
    let chat = h.messages()[0].conversation_id;
    assert_eq!(h.store.mark_read(chat).await.unwrap().len(), 1);
}

async fn nothing_queued(h: &Harness) -> bool {
    h.store
        .marks_to_push(h.account.id)
        .await
        .unwrap()
        .is_empty()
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

/// Read on the phone, then marked unread there: Pulse follows both, and
/// tells the open conversation.
#[tokio::test(start_paused = true)]
async fn marks_made_elsewhere_are_followed_both_ways() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;

    other_client(&h, uid, FlagChange::Add(Flag::Seen)).await;
    eventually("read", || async { h.messages()[0].seen }).await;

    let mut events = h.events.subscribe();
    other_client(&h, uid, FlagChange::Remove(Flag::Seen)).await;
    eventually("unread", || async { !h.messages()[0].seen }).await;
    let conversation = h.messages()[0].conversation_id;
    eventually("said so", || {
        let told = std::iter::from_fn(|| events.try_recv())
            .any(|event| event == CoreEvent::MessagesChanged { conversation });
        async move { told }
    })
    .await;
    assert!(
        !seen_on_server(&h, uid),
        "Pulse left the server's flag alone"
    );
    workers.shutdown().await;
}

/// Read in Pulse and pushed; another client then marks it unread.
#[tokio::test(start_paused = true)]
async fn mail_read_here_can_be_marked_unread_elsewhere() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    mark_read(&h).await;
    workers.sync_now(Some(h.account.id));
    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    assert!(seen_on_server(&h, uid));

    other_client(&h, uid, FlagChange::Remove(Flag::Seen)).await;

    eventually("unread", || async { !h.messages()[0].seen }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn unread_marks_reach_the_server() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    mark_read(&h).await;
    workers.sync_now(Some(h.account.id));
    eventually("seen on the server", || async { seen_on_server(&h, uid) }).await;

    let chat = h.messages()[0].conversation_id;
    assert!(h.store.mark_unread(chat).await.unwrap().is_some());
    workers.sync_now(Some(h.account.id));

    eventually("unseen on the server", || async {
        !seen_on_server(&h, uid)
    })
    .await;
    run_for(Duration::from_secs(180)).await;
    assert!(!h.messages()[0].seen, "it stays unread here");
    assert!(nothing_queued(&h).await);
    workers.shutdown().await;
}

/// A read-only folder never takes the mark: it is not tried again, and
/// the flag the server keeps does not make the message unread here.
#[tokio::test(start_paused = true)]
async fn a_mark_the_server_refuses_stays_here() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    h.server.refuse_flags(OWNER, "INBOX");
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;

    mark_read(&h).await;
    workers.sync_now(Some(h.account.id));

    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    run_for(Duration::from_secs(300)).await;
    assert!(!seen_on_server(&h, uid));
    assert!(h.messages()[0].seen, "read here");
    workers.shutdown().await;
}

/// Without CONDSTORE the flags are read again every `flag_refresh`, also
/// when nothing else ends the wait in IDLE before.
#[tokio::test(start_paused = true)]
async fn flags_are_polled_in_time_without_condstore() {
    let settings = SyncSettings {
        idle_wait: Duration::from_secs(29 * 60),
        flag_refresh: Duration::from_secs(10 * 60),
        ..settings()
    };
    let h = Harness::with_settings(ProviderKind::Generic, settings).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    run_for(Duration::from_secs(9 * 60)).await;

    other_client(&h, uid, FlagChange::Add(Flag::Seen)).await;

    run_for(Duration::from_secs(3 * 60)).await;
    assert!(h.messages()[0].seen);
    workers.shutdown().await;
}

/// With CONDSTORE a change is heard at once, both ways; the clock plays no
/// part (`flag_refresh` is a day).
#[tokio::test(start_paused = true)]
async fn condstore_changes_are_followed_at_once() {
    let h = condstore_harness().await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    h.deliver("INBOX", "m2@pulse.example", DAY);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    let seen = || {
        let messages = h.messages();
        let message = |id: &str| messages.iter().find(|m| m.message_id_header == id);
        (
            message("m1@pulse.example").unwrap().seen,
            message("m2@pulse.example").unwrap().seen,
        )
    };

    for (change, expected) in [
        (FlagChange::Add(Flag::Seen), true),
        (FlagChange::Remove(Flag::Seen), false),
    ] {
        other_client(&h, uid, change).await;
        run_for(Duration::from_secs(120)).await;
        assert_eq!(seen(), (expected, false));
    }
    workers.shutdown().await;
}

/// Marks changed elsewhere while Pulse was not running are heard at the
/// next start: from the stored HIGHESTMODSEQ, and without one (forgotten
/// by migration 0013) from the newest messages' flags.
#[tokio::test(start_paused = true)]
async fn condstore_changes_made_while_pulse_was_closed_are_followed() {
    let h = condstore_harness().await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let mut change = FlagChange::Add(Flag::Seen);
    for (forget, seen) in [(false, true), (true, false)] {
        let workers = h.start().await;
        eventually("idle", || async {
            workers.activity(h.account.id) == AccountActivity::Idle
        })
        .await;
        workers.shutdown().await;
        let mut cursor = h
            .store
            .cursor(h.account.id, "INBOX")
            .await
            .unwrap()
            .unwrap();
        assert!(cursor.highest_modseq.is_some());
        if forget {
            cursor.highest_modseq = None;
            let batch = batch(&h.account, Vec::new(), Some(cursor));
            h.store.ingest(&batch).await.unwrap();
        }

        other_client(&h, uid, change).await;
        change = FlagChange::Remove(Flag::Seen);
        let workers = h.start().await;
        eventually("followed", || async { h.messages()[0].seen == seen }).await;
        workers.shutdown().await;
    }
}

async fn condstore_harness() -> Harness {
    let settings = SyncSettings {
        flag_refresh: DAY,
        ..settings()
    };
    let h = Harness::with_settings(ProviderKind::Generic, settings).await;
    h.server.use_condstore(OWNER, "INBOX");
    h
}

fn starred_on_server(h: &Harness, uid: u32) -> bool {
    let flags = h.server.flags_of(OWNER, "INBOX", uid);
    flags.is_some_and(|flags| flags.flagged)
}

/// Starred while there is no connection: the star waits, reaches the server
/// with the next one, and comes off there, too.
#[tokio::test(start_paused = true)]
async fn a_star_reaches_the_server_also_later() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    workers.shutdown().await;
    let id = h.messages()[0].id;
    assert!(h.store.set_starred(id, true).await.unwrap().is_some());
    assert!(!nothing_queued(&h).await);

    let workers = h.start().await;
    eventually("starred there", || async { starred_on_server(&h, uid) }).await;
    eventually("queue cleared", || async { nothing_queued(&h).await }).await;
    assert!(!seen_on_server(&h, uid), "it is still unread");

    h.store.set_starred(id, false).await.unwrap();
    workers.sync_now(Some(h.account.id));
    eventually("no star there", || async { !starred_on_server(&h, uid) }).await;
    workers.shutdown().await;
}

/// A star put or taken off by another client shows here, and Pulse leaves
/// the server's flag alone.
#[tokio::test(start_paused = true)]
async fn stars_made_elsewhere_are_followed_both_ways() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;

    for (change, starred) in [
        (FlagChange::Add(Flag::Flagged), true),
        (FlagChange::Remove(Flag::Flagged), false),
    ] {
        other_client(&h, uid, change).await;
        eventually("followed", || async { h.messages()[0].starred == starred }).await;
        run_for(Duration::from_secs(180)).await;
        assert_eq!(starred_on_server(&h, uid), starred);
        assert!(!h.messages()[0].seen);
    }
    workers.shutdown().await;
}

/// The star comes with the message, not with a later look at the flags: that
/// one does not reach far back.
#[tokio::test(start_paused = true)]
async fn mail_starred_before_pulse_sees_it_has_its_star() {
    let only_the_newest = SyncSettings {
        flag_window: 0,
        ..settings()
    };
    let h = Harness::with_settings(ProviderKind::Generic, only_the_newest).await;
    let raw = FakeMimeCodec::mail("m1@pulse.example", PEER, &[OWNER], START.as_millis());
    let flagged = MessageFlags {
        flagged: true,
        ..MessageFlags::default()
    };
    h.server
        .deliver_with_flags(OWNER, "INBOX", &raw, Some(START), flagged)
        .unwrap();
    h.deliver("INBOX", "m2@pulse.example", DAY);
    let workers = h.start().await;
    eventually("both stored", || async { h.messages().len() == 2 }).await;
    let starred = |id: &str| {
        let messages = h.messages();
        let message = messages.iter().find(|m| m.message_id_header == id);
        message.unwrap().starred
    };
    assert!(starred("m1@pulse.example"));
    assert!(!starred("m2@pulse.example"));
    workers.shutdown().await;
}
