//! The sync worker against the in-memory server and store (spec §4).

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::Credentials;
use pulse_core::model::{
    AccountActivity, Flag, FlagChange, Notice, ProviderKind, UnreadableReason,
};
use pulse_core::ports::{AccountRepo, MailTransport, MessageRepo, SyncStateRepo, WorkerControl};
use pulse_core::testing::fixtures::OWNER;
use pulse_core::{CoreError, Secret};
use support::{DAY, Harness, PEER, START, eventually, run_for};

#[tokio::test(start_paused = true)]
async fn backfill_then_new_mail_through_idle() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=7 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("history stored", || async { h.messages().len() == 7 }).await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    let cursor = h
        .store
        .cursor(h.account.id, "INBOX")
        .await
        .unwrap()
        .unwrap();
    assert!(cursor.backfill_done);
    assert_eq!(cursor.high_uid, 7);

    let connections = h.server.connections();
    h.deliver("INBOX", "m8@pulse.example", Duration::ZERO);
    eventually("new mail stored", || async { h.messages().len() == 8 }).await;
    assert_eq!(h.server.connections(), connections, "IDLE, not a reconnect");
    workers.shutdown().await;
    assert_eq!(workers.activity(h.account.id), AccountActivity::Stopped);
}

#[tokio::test(start_paused = true)]
async fn only_the_history_window_is_backfilled() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("old{n}@pulse.example"), 90 * DAY);
    }
    for n in 1..=4 {
        h.deliver("INBOX", &format!("new{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("window stored", || async { h.messages().len() == 4 }).await;
    run_for(Duration::from_secs(120)).await;
    assert!(h.ids().iter().all(|id| id.starts_with("new")));
    let cursor = h
        .store
        .cursor(h.account.id, "INBOX")
        .await
        .unwrap()
        .unwrap();
    assert!(cursor.backfill_done);
    workers.shutdown().await;
}

/// The user asks for more history: what the shorter window left on the
/// server comes, without a notice.
#[tokio::test(start_paused = true)]
async fn a_longer_history_brings_the_older_mail() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.deliver("INBOX", "old@pulse.example", 90 * DAY);
    h.deliver("INBOX", "new@pulse.example", DAY);
    let workers = h.start().await;
    eventually("window stored", || async { h.messages().len() == 1 }).await;
    run_for(Duration::from_secs(120)).await;
    assert_eq!(h.ids(), ["new@pulse.example"]);

    workers.stop_account(h.account.id).await.unwrap();
    let mut account = h.account.clone();
    account.history_days = None;
    h.store.update_account(&account).await.unwrap();
    workers.start_account(h.account.id).await.unwrap();
    eventually("all stored", || async { h.messages().len() == 2 }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn expunged_uids_are_skipped_not_refetched() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    for n in 1..=5 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), Duration::ZERO);
    }
    h.server.expunge(OWNER, "INBOX", 2);
    h.server.expunge(OWNER, "INBOX", 4);
    eventually("survivors stored", || async { h.messages().len() == 3 }).await;
    let cursor = h
        .store
        .cursor(h.account.id, "INBOX")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cursor.high_uid, 5);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_uidvalidity_change_resyncs_without_duplicates() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 4 }).await;
    let before = h
        .store
        .cursor(h.account.id, "INBOX")
        .await
        .unwrap()
        .unwrap();

    h.server.reset_uidvalidity(OWNER, "INBOX");
    workers.sync_now(Some(h.account.id));
    eventually("new cursor", || async {
        let cursor = h.store.cursor(h.account.id, "INBOX").await.unwrap();
        cursor.is_some_and(|c| c.uidvalidity != before.uidvalidity && c.backfill_done)
    })
    .await;
    assert_eq!(h.messages().len(), 4, "stored once");
    let message = &h.messages()[0];
    let locations = h.store.message_locations(message.id).await.unwrap();
    assert_eq!(locations.len(), 1);
    assert_ne!(locations[0].uidvalidity, before.uidvalidity);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn poison_messages_are_isolated_and_recorded() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=6 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    let unparseable = b"Unreadable: yes\r\nFrom: anna@pulse.example\r\n\r\nx".to_vec();
    let bad_parse = h.deliver_raw("INBOX", unparseable, DAY);
    h.server.refuse_fetch(OWNER, "INBOX", 3);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert_eq!(h.messages().len(), 5);
    let unreadable = h.store.unreadable_messages(h.account.id).await.unwrap();
    let found: Vec<_> = unreadable
        .iter()
        .map(|u| (u.location.uid, u.reason))
        .collect();
    assert_eq!(
        found,
        vec![
            (3, UnreadableReason::RefusedByServer),
            (bad_parse, UnreadableReason::NotParseable)
        ]
    );
    // A refused fetch ends the session: bisecting reconnected.
    assert!(h.server.connections() > 2);
    workers.sync_now(Some(h.account.id));
    run_for(Duration::from_secs(30)).await;
    assert_eq!(
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .len(),
        2
    );
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_large_message_is_stored_from_its_header_and_text_part() {
    let h = Harness::new(ProviderKind::Generic).await;
    let attachment = "A".repeat(2_000);
    let raw = format!(
        "From: {PEER}\r\nTo: {OWNER}\r\nMessage-ID: <big@pulse.example>\r\nDate: {}\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nSee the plan\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=plan.pdf\r\n\r\n\
         {attachment}\r\n--b--\r\n",
        START.as_millis()
    );
    h.deliver_raw("INBOX", raw.into_bytes(), DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    let message = &h.messages()[0];
    assert!(message.partial);
    assert!(message.body_text.contains("See the plan"));
    assert_eq!(message.attachments.len(), 1);
    assert_eq!(message.attachments[0].meta.part_path, "2");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn mail_read_elsewhere_becomes_read() {
    let h = Harness::new(ProviderKind::Generic).await;
    let uid = h.deliver("INBOX", "m1@pulse.example", DAY);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    assert!(!h.messages()[0].seen);

    let credentials = Credentials::Password(Secret::from("owner-pw".to_owned()));
    let mut other_client = h.server.connect(&h.account, &credentials).await.unwrap();
    let status = other_client.folder_status("INBOX").await.unwrap();
    other_client
        .store_flags(
            "INBOX",
            status.uidvalidity,
            &[uid],
            FlagChange::Add(Flag::Seen),
        )
        .await
        .unwrap();
    eventually("read", || async { h.messages()[0].seen }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn offline_retries_with_backoff_and_bad_credentials_wait_for_the_user() {
    let h = Harness::new(ProviderKind::Generic).await;
    for _ in 0..3 {
        h.server
            .fail_next_connection(CoreError::Network("down".into()));
    }
    let workers = h.start().await;
    eventually("offline", || async {
        workers.activity(h.account.id) == AccountActivity::Offline
    })
    .await;
    // 5 s, 10 s, 20 s at most, with jitter.
    eventually("back online", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert!(h.clock_elapsed() <= Duration::from_secs(40));

    h.server
        .fail_next_connection(CoreError::Auth("refused".into()));
    h.server
        .fail_next_connection(CoreError::Auth("refused".into()));
    // Ends the session so the worker reconnects.
    h.server.refuse_fetch(OWNER, "INBOX", 1);
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    eventually("needs sign-in", || async {
        workers.activity(h.account.id) == AccountActivity::NeedsSignIn
    })
    .await;
    run_for(Duration::from_secs(300)).await;
    assert_eq!(workers.activity(h.account.id), AccountActivity::NeedsSignIn);
    workers.sync_now(Some(h.account.id));
    eventually("idle again", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    workers.shutdown().await;
}

/// A sleep kills the connection without a word: the worker must look again
/// on waking, not when its IDLE is renewed half an hour later (spec §4,
/// audit 2026-12-23, item 4). The network is not there at once.
#[tokio::test(start_paused = true)]
async fn mail_that_came_during_a_sleep_shows_soon_after_waking() {
    let mut settings = support::settings();
    settings.idle_wait = Duration::from_secs(29 * 60);
    let h = Harness::with_settings(ProviderKind::Generic, settings).await;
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
    // Long enough for the backoff to reach its cap.
    run_for(Duration::from_secs(3_600)).await;
    h.sleep_computer(Duration::from_secs(8 * 3_600));
    run_for(Duration::from_secs(40)).await;
    h.server.set_offline(false);
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    run_for(Duration::from_secs(40)).await;
    assert_eq!(h.messages().len(), 1);
    workers.shutdown().await;
}

/// The same with a connection that looks alive: only the clock tells.
#[tokio::test(start_paused = true)]
async fn waking_syncs_an_account_that_waits_in_idle() {
    let mut settings = support::settings();
    settings.idle_wait = Duration::from_secs(29 * 60);
    let h = Harness::with_settings(ProviderKind::Generic, settings).await;
    let workers = h.start().await;
    let idle = || async { workers.activity(h.account.id) == AccountActivity::Idle };
    eventually("idle", idle).await;
    let mut events = h.events.subscribe();
    run_for(Duration::from_secs(300)).await;
    while events.try_recv().is_some() {}
    h.sleep_computer(Duration::from_secs(3_600));
    run_for(Duration::from_secs(60)).await;
    let mut synced = false;
    while let Some(event) = events.try_recv() {
        synced |= matches!(event, pulse_core::events::CoreEvent::SyncProgress { .. });
    }
    assert!(synced);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stop_account_ends_its_worker() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    workers.stop_account(h.account.id).await.unwrap();
    assert_eq!(workers.activity(h.account.id), AccountActivity::Stopped);
    let connections = h.server.connections();
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.server.connections(), connections);
    assert!(h.messages().is_empty());
    workers.shutdown().await;
}

/// An account being deleted (hidden, its rows going in batches) never
/// syncs again: starting it is refused and opens no connection.
#[tokio::test(start_paused = true)]
async fn an_account_being_deleted_is_never_started() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.store.begin_account_deletion(h.account.id).await.unwrap();
    let workers = pulse_sync::Supervisor::start(h.ctx.clone());

    let result = workers.start_account(h.account.id).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
    run_for(Duration::from_secs(60)).await;
    assert_eq!(h.server.connections(), 0);
    workers.shutdown().await;
}

/// `shutdown` stops every worker, and none starts afterwards: a late
/// `start_account` must not leave a worker the runtime no longer stops.
#[tokio::test(start_paused = true)]
async fn shutdown_stops_the_workers_for_good() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    workers.shutdown().await;
    assert_eq!(workers.activity(h.account.id), AccountActivity::Stopped);
    assert!(matches!(
        workers.start_account(h.account.id).await,
        Err(CoreError::Validation(_))
    ));
    let connections = h.server.connections();
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    run_for(Duration::from_secs(600)).await;
    assert_eq!(h.server.connections(), connections);
    assert!(h.messages().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_deleted_sent_folder_is_dropped_from_the_plan() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.server.remove_folder(OWNER, "Sent");
    let removed_at = h.clock_elapsed();
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    eventually("stored", || async { h.messages().len() == 1 }).await;
    assert!(
        h.clock_elapsed() - removed_at < Duration::from_secs(5),
        "no error pause"
    );
    eventually("idle again", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    workers.shutdown().await;
}

/// A server refusing every fetch for a while is in trouble, not its
/// messages: nothing is recorded, and the mail comes once it recovers.
#[tokio::test(start_paused = true)]
async fn an_outage_records_no_good_message() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    h.server.set_fetch_outage(OWNER, "INBOX", true);
    let workers = h.start().await;
    run_for(Duration::from_secs(120)).await;
    assert!(h.messages().is_empty());
    let recorded = h.store.unreadable_messages(h.account.id).await.unwrap();
    assert!(recorded.is_empty(), "{recorded:?}");

    h.server.set_fetch_outage(OWNER, "INBOX", false);
    workers.sync_now(Some(h.account.id));
    eventually("stored", || async { h.messages().len() == 4 }).await;
    let recorded = h.store.unreadable_messages(h.account.id).await.unwrap();
    assert!(recorded.is_empty(), "{recorded:?}");
    workers.shutdown().await;
}

/// A message the server lists without its body is recorded, not skipped,
/// and fetched again later: stored if it comes, forgotten if it is gone.
#[tokio::test(start_paused = true)]
async fn a_message_listed_without_its_body_is_fetched_again_later() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=4 {
        h.deliver("INBOX", &format!("m{n}@pulse.example"), DAY);
    }
    h.server.set_body_omitted(OWNER, "INBOX", 2, true);
    h.server.set_body_omitted(OWNER, "INBOX", 3, true);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert_eq!(h.ids(), ["m1@pulse.example", "m4@pulse.example"]);
    let recorded = h.store.unreadable_messages(h.account.id).await.unwrap();
    let found: Vec<_> = recorded
        .iter()
        .map(|u| (u.location.uid, u.reason, u.attempts))
        .collect();
    assert_eq!(
        found,
        [
            (2, UnreadableReason::Unavailable, 0),
            (3, UnreadableReason::Unavailable, 0)
        ]
    );

    h.server.set_body_omitted(OWNER, "INBOX", 2, false);
    h.server.expunge(OWNER, "INBOX", 3);
    run_for(Duration::from_secs(61 * 60)).await;
    workers.sync_now(Some(h.account.id));
    eventually("fetched again", || async { h.messages().len() == 3 }).await;
    eventually("records ended", || async {
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .is_empty()
    })
    .await;
    workers.shutdown().await;
}

/// A refused text part leaves a large message without its bubble text;
/// the message is still stored from its header.
#[tokio::test(start_paused = true)]
async fn a_refused_text_part_still_stores_the_message() {
    let h = Harness::new(ProviderKind::Generic).await;
    let attachment = "A".repeat(2_000);
    let raw = format!(
        "From: {PEER}\r\nTo: {OWNER}\r\nMessage-ID: <big@pulse.example>\r\nDate: {}\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nSee the plan\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=plan.pdf\r\n\r\n\
         {attachment}\r\n--b--\r\n",
        START.as_millis()
    );
    let uid = h.deliver_raw("INBOX", raw.into_bytes(), DAY);
    h.server.refuse_fetch_part(OWNER, "INBOX", uid);
    let workers = h.start().await;
    eventually("stored", || async { h.messages().len() == 1 }).await;
    let message = &h.messages()[0];
    assert!(message.partial);
    assert!(!message.body_text.contains("See the plan"));
    assert_eq!(message.attachments.len(), 1);
    workers.shutdown().await;
}

/// Gmail lists drafts in "All Mail" with `\Draft`: they are not mail.
#[tokio::test(start_paused = true)]
async fn drafts_on_the_server_are_skipped() {
    let h = Harness::new(ProviderKind::Generic).await;
    let draft = h.deliver("INBOX", "draft@pulse.example", DAY);
    h.deliver("INBOX", "m1@pulse.example", DAY);
    let credentials = Credentials::Password(Secret::from("owner-pw".to_owned()));
    let mut other_client = h.server.connect(&h.account, &credentials).await.unwrap();
    let status = other_client.folder_status("INBOX").await.unwrap();
    other_client
        .store_flags(
            "INBOX",
            status.uidvalidity,
            &[draft],
            FlagChange::Add(Flag::Draft),
        )
        .await
        .unwrap();
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert_eq!(h.ids(), ["m1@pulse.example"]);
    assert!(
        h.store
            .unreadable_messages(h.account.id)
            .await
            .unwrap()
            .is_empty()
    );
    workers.shutdown().await;
}

/// Batches the byte budget cuts short (about two messages here) skip
/// nothing, in backfill or in new mail.
#[tokio::test(start_paused = true)]
async fn batches_cut_by_the_byte_budget_skip_nothing() {
    let h = Harness::new(ProviderKind::Generic).await;
    for n in 1..=8 {
        h.deliver("INBOX", &format!("old{n}@pulse.example"), DAY);
    }
    let workers = h.start().await;
    eventually("history", || async { h.messages().len() == 8 }).await;
    for n in 1..=7 {
        h.deliver("INBOX", &format!("new{n}@pulse.example"), Duration::ZERO);
    }
    eventually("new mail", || async { h.messages().len() == 15 }).await;
    workers.shutdown().await;
}

/// Only mail that arrives notifies: history fetched by backfill does not.
#[tokio::test(start_paused = true)]
async fn new_mail_notifies_and_history_does_not() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.deliver("INBOX", "old1@pulse.example", DAY);
    h.deliver("INBOX", "old2@pulse.example", DAY);
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    assert!(h.notices.notices().is_empty(), "{:?}", h.notices.notices());
    h.deliver("INBOX", "new@pulse.example", Duration::ZERO);
    eventually("stored", || async { h.messages().len() == 3 }).await;
    eventually("notified", || async { h.notices.notices().len() == 1 }).await;
    assert!(matches!(
        h.notices.notices()[0],
        Notice::NewMessage {
            sender: Some(_),
            ..
        }
    ));
    workers.shutdown().await;
}

/// A notice that cannot be shown never holds up sync.
#[tokio::test(start_paused = true)]
async fn a_notifier_error_does_not_stop_sync() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.notices
        .fail_next(CoreError::Protocol("no notification center".into()));
    h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
    eventually("first stored", || async { h.messages().len() == 1 }).await;
    h.deliver("INBOX", "m2@pulse.example", Duration::ZERO);
    eventually("second stored", || async { h.messages().len() == 2 }).await;
    eventually("second notified", || async {
        h.notices.notices().len() == 1
    })
    .await;
    workers.shutdown().await;
}

/// A bug that panics inside a sync worker (here: the transport) does not
/// leave the account unsynced: the supervisor starts a new worker after a
/// backoff, and it picks up where the store says.
#[tokio::test(start_paused = true)]
async fn a_sync_worker_that_panics_is_restarted() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.deliver("INBOX", "m1@pulse.example", DAY);
    h.server.panic_next_connection();
    let workers = h.start().await;
    eventually("stored after a restart", || async {
        h.messages().len() == 1
    })
    .await;
    eventually("idle", || async {
        workers.activity(h.account.id) == AccountActivity::Idle
    })
    .await;
    h.deliver("INBOX", "m2@pulse.example", Duration::ZERO);
    eventually("new mail too", || async { h.messages().len() == 2 }).await;
    workers.shutdown().await;
}

/// A worker that panicked is not started again once its account was
/// stopped while it waited for the restart.
#[tokio::test(start_paused = true)]
async fn a_panicked_worker_of_a_stopped_account_is_not_restarted() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.panic_next_connection();
    let workers = h.start().await;
    eventually("failed", || async {
        workers.activity(h.account.id) == AccountActivity::Failed
    })
    .await;
    workers.stop_account(h.account.id).await.unwrap();
    let connections = h.server.connections();
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(h.server.connections(), connections, "no restart");
    workers.shutdown().await;
}

/// The same after a shutdown: nothing is restarted.
#[tokio::test(start_paused = true)]
async fn a_panicked_worker_is_not_restarted_after_shutdown() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.panic_next_connection();
    let workers = h.start().await;
    eventually("failed", || async {
        workers.activity(h.account.id) == AccountActivity::Failed
    })
    .await;
    workers.shutdown().await;
    let connections = h.server.connections();
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(h.server.connections(), connections, "no restart");
}

/// A worker started from another tokio runtime (the UI's, when it adds an
/// account) runs on the supervisor's runtime, with its large stacks, and
/// lives on when that other runtime ends (review I1 of the M2.4 plan).
#[test]
fn a_worker_started_from_another_runtime_outlives_it() {
    let main = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (h, workers) = main.block_on(async {
        let h = Harness::new(ProviderKind::Generic).await;
        let workers = pulse_sync::Supervisor::start(h.ctx.clone());
        (h, workers)
    });
    let other = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    other.block_on(workers.start_account(h.account.id)).unwrap();
    drop(other);
    main.block_on(async {
        h.deliver("INBOX", "m1@pulse.example", Duration::ZERO);
        eventually("synced", || async { h.messages().len() == 1 }).await;
        workers.shutdown().await;
    });
}
