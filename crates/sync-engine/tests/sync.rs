//! The sync worker against the in-memory server and store (spec §4).

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::time::Duration;

use pulse_core::model::Credentials;
use pulse_core::model::{AccountActivity, Flag, FlagChange, ProviderKind, UnreadableReason};
use pulse_core::ports::{MailTransport, MessageRepo, SyncStateRepo, WorkerControl};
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
            (2, UnreadableReason::Unavailable, 1),
            (3, UnreadableReason::Unavailable, 1)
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
