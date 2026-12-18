//! The outbox worker against the in-memory server and store (spec §5,
//! ADR 0004): every send outcome, reconciliation, recovery after a crash.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use pulse_core::model::{
    FolderRole, MessageStatus, OutboxJob, OutboxState, ProviderKind, SendOutcome,
};
use pulse_core::ports::{AccountRepo, MessageRepo, OutboxRepo, SyncStateRepo, WorkerControl};
use pulse_core::testing::fixtures::OWNER;
use pulse_core::testing::{FakeMimeCodec, RecordingWorkers};
use pulse_core::{CoreError, CoreResult, OutboxJobId};
use pulse_sync::Supervisor;
use support::{Harness, PEER, START, eventually, run_for};

/// Queues "Hi Anna" without waking anyone, as if before a restart.
async fn queue(h: &Harness) -> OutboxJobId {
    let send = h.send_service(Arc::new(RecordingWorkers::new()));
    send.send(Harness::request(h.chat().await, "Hi Anna"))
        .await
        .unwrap()
}

async fn job(h: &Harness, id: OutboxJobId) -> CoreResult<OutboxJob> {
    h.store.outbox_job(id).await
}

async fn status(h: &Harness, id: OutboxJobId) -> MessageStatus {
    let message_id = h
        .messages()
        .into_iter()
        .find(|m| m.direction == pulse_core::model::Direction::Outgoing)
        .unwrap()
        .id;
    let _ = id;
    h.store.message(message_id).await.unwrap().status
}

fn inbox_of_anna(h: &Harness) -> usize {
    h.server
        .sent()
        .iter()
        .filter(|m| m.envelope.recipients().iter().any(|r| r.as_str() == PEER))
        .count()
}

#[tokio::test(start_paused = true)]
async fn accepted_mail_is_copied_to_sent_once_and_synced_back_once() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    let send = h.send_service(workers.clone());
    let id = send
        .send(Harness::request(h.chat().await, "Hi Anna"))
        .await
        .unwrap();

    eventually("job done", || async { job(&h, id).await.is_err() }).await;
    assert_eq!(status(&h, id).await, MessageStatus::Sent);
    assert_eq!(inbox_of_anna(&h), 1);
    // The copy in Sent comes back through sync as a location of the same
    // message, not a second bubble.
    workers.sync_now(None);
    eventually("copy synced", || async {
        let message = h.messages().into_iter().next().unwrap();
        !h.store
            .message_locations(message.id)
            .await
            .unwrap()
            .is_empty()
    })
    .await;
    assert_eq!(h.messages().len(), 1);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn transient_failures_retry_later_and_permanent_ones_wait_for_the_user() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server
        .push_send_outcome(SendOutcome::Transient("busy".into()));
    let first = queue(&h).await;
    let workers = h.start().await;
    eventually("retry scheduled", || async {
        job(&h, first)
            .await
            .is_ok_and(|j| j.attempts == 1 && j.state == OutboxState::Queued)
    })
    .await;
    let retry_at = job(&h, first).await.unwrap().next_attempt_at.unwrap();
    // The attempt ran at START; the first retry waits 30 s plus jitter.
    assert!(retry_at.as_millis() - START.as_millis() >= 30_000);
    eventually("sent on retry", || async { job(&h, first).await.is_err() }).await;
    assert_eq!(inbox_of_anna(&h), 1);

    h.server
        .push_send_outcome(SendOutcome::Permanent("no such user".into()));
    let send = h.send_service(workers.clone());
    let second = send
        .send(Harness::request(h.chat().await, "Again"))
        .await
        .unwrap();
    eventually("failed", || async {
        job(&h, second)
            .await
            .is_ok_and(|j| j.state == OutboxState::Failed)
    })
    .await;
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(inbox_of_anna(&h), 1, "never retried automatically");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_unknown_outcome_is_never_sent_again() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server
        .push_send_outcome(SendOutcome::Unknown("eof after DATA".into()));
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("uncertain", || async {
        job(&h, id)
            .await
            .is_ok_and(|j| j.state == OutboxState::Uncertain)
    })
    .await;
    run_for(Duration::from_secs(24 * 3_600)).await;
    let job = job(&h, id).await.unwrap();
    assert_eq!(job.state, OutboxState::Uncertain);
    assert_eq!(job.next_attempt_at, None, "generic IMAP: the user decides");
    assert_eq!(inbox_of_anna(&h), 0);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_uncertain_gmail_send_found_in_sent_becomes_sent() {
    let h = Harness::new(ProviderKind::Gmail).await;
    h.server
        .push_send_outcome(SendOutcome::Unknown("eof after DATA".into()));
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("uncertain", || async {
        job(&h, id)
            .await
            .is_ok_and(|j| j.state == OutboxState::Uncertain)
    })
    .await;
    // Gmail saved it after all.
    let header = job(&h, id).await.unwrap().message_id_header;
    let copy = FakeMimeCodec::mail(&header, OWNER, &[PEER], 0);
    h.server.deliver(OWNER, "Sent", &copy, None);
    eventually("reconciled", || async { job(&h, id).await.is_err() }).await;
    assert_eq!(status(&h, id).await, MessageStatus::Sent);
    assert_eq!(inbox_of_anna(&h), 0, "never re-sent");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn offline_sends_wait_without_using_up_attempts() {
    let h = Harness::new(ProviderKind::Generic).await;
    let id = queue(&h).await;
    for _ in 0..20 {
        h.server
            .fail_next_connection(CoreError::Network("down".into()));
    }
    let workers = h.start().await;
    eventually("sent once online", || async { job(&h, id).await.is_err() }).await;
    assert_eq!(inbox_of_anna(&h), 1);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_send_interrupted_by_a_crash_becomes_uncertain() {
    let h = Harness::new(ProviderKind::Generic).await;
    let id = queue(&h).await;
    let mut crashed = job(&h, id).await.unwrap();
    crashed.start_sending().unwrap();
    h.store
        .save_job(&crashed, OutboxState::Queued)
        .await
        .unwrap();

    let workers = h.start().await;
    eventually("uncertain", || async {
        job(&h, id)
            .await
            .is_ok_and(|j| j.state == OutboxState::Uncertain)
    })
    .await;
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(inbox_of_anna(&h), 0);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_pending_append_after_a_crash_does_not_duplicate_the_copy() {
    let h = Harness::new(ProviderKind::Generic).await;
    let id = queue(&h).await;
    let mut accepted = job(&h, id).await.unwrap();
    accepted.start_sending().unwrap();
    h.store
        .save_job(&accepted, OutboxState::Queued)
        .await
        .unwrap();
    accepted
        .record_outcome(
            SendOutcome::Accepted,
            h.clock.now_for_tests(),
            ProviderKind::Generic,
        )
        .unwrap();
    h.store
        .save_job(&accepted, OutboxState::Sending)
        .await
        .unwrap();
    // The append happened, its answer was lost.
    let copy = FakeMimeCodec::mail(&accepted.message_id_header, OWNER, &[PEER], 0);
    h.server.deliver(OWNER, "Sent", &copy, None);
    h.store
        .save_folders(
            h.account.id,
            &[
                pulse_core::model::Folder {
                    name: "INBOX".into(),
                    role: Some(FolderRole::Inbox),
                },
                pulse_core::model::Folder {
                    name: "Sent".into(),
                    role: Some(FolderRole::Sent),
                },
            ],
        )
        .await
        .unwrap();

    let workers = h.start().await;
    eventually("finished", || async { job(&h, id).await.is_err() }).await;
    workers.sync_now(None);
    run_for(Duration::from_secs(60)).await;
    let sent = h.store.cursor(h.account.id, "Sent").await.unwrap().unwrap();
    assert_eq!(sent.high_uid, 1, "one copy in Sent");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_stopped_account_sends_nothing() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = Supervisor::start(h.ctx.clone());
    let id = queue(&h).await;
    workers.wake_outbox();
    run_for(Duration::from_secs(600)).await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    workers.start_account(h.account.id).await.unwrap();
    eventually("sent", || async { job(&h, id).await.is_err() }).await;
    workers.stop_account(h.account.id).await.unwrap();
    h.store.delete_account(h.account.id).await.unwrap();
    workers.shutdown().await;
}

/// Bcc recipients are in the SMTP envelope; the bytes sent and the copy
/// in Sent never name them.
#[tokio::test(start_paused = true)]
async fn bcc_goes_into_the_envelope_only() {
    let h = Harness::new(ProviderKind::Generic).await;
    let quiet = h.send_service(Arc::new(RecordingWorkers::new()));
    let mut request = Harness::request(h.chat().await, "Hi Anna");
    request.bcc = vec![pulse_core::testing::fixtures::mailbox(
        "dana@pulse.example",
        None,
    )];
    let id = quiet.send(request).await.unwrap();
    let workers = h.start().await;
    eventually("sent and copied", || async { job(&h, id).await.is_err() }).await;
    let sent = h.server.sent();
    let recipients: Vec<&str> = sent[0]
        .envelope
        .recipients()
        .iter()
        .map(|a| a.as_str())
        .collect();
    assert_eq!(recipients, [PEER, "dana@pulse.example"]);
    assert!(!String::from_utf8_lossy(&sent[0].mime).contains("dana"));
    let copy = h.server.raw_messages(OWNER, "Sent");
    assert_eq!(copy.len(), 1);
    assert!(!String::from_utf8_lossy(&copy[0]).contains("dana"));
    workers.shutdown().await;
}

/// A second, never-started account holds `outbox_batch` due jobs; the
/// started account's job must still go out (review probe).
#[tokio::test(start_paused = true)]
async fn a_stopped_accounts_full_batch_does_not_block_others() {
    use pulse_core::ports::ConversationRepo;
    use pulse_core::testing::fixtures::{account_at, mailbox};
    let h = Harness::new(ProviderKind::Generic).await;
    let other = account_at("ben@pulse.example");
    h.store.insert_account(&other).await.unwrap();
    let ben_chat = h
        .store
        .open_direct(other.id, &mailbox(PEER, None), START)
        .await
        .unwrap();
    let quiet = h.send_service(Arc::new(RecordingWorkers::new()));
    for n in 0..h.ctx.settings.outbox_batch {
        quiet
            .send(Harness::request(ben_chat.id, &format!("from ben {n}")))
            .await
            .unwrap();
    }
    let mine = quiet
        .send(Harness::request(h.chat().await, "Hi Anna"))
        .await
        .unwrap();
    let workers = h.start().await;
    eventually("owner's job sent", || async {
        job(&h, mine).await.is_err()
    })
    .await;
    workers.shutdown().await;
}

/// An `Accepted` job whose Sent copy fails for a reason of its own must
/// not stop other jobs; the copy is given up after a few tries (review
/// probe).
#[tokio::test(start_paused = true)]
async fn a_failing_sent_copy_does_not_block_the_outbox() {
    use pulse_core::model::Folder;
    use pulse_core::ports::BlobStore;
    let h = Harness::new(ProviderKind::Generic).await;
    let quiet = h.send_service(Arc::new(RecordingWorkers::new()));
    let first = quiet
        .send(Harness::request(h.chat().await, "one"))
        .await
        .unwrap();
    let mut accepted = h.store.outbox_job(first).await.unwrap();
    accepted.start_sending().unwrap();
    h.store
        .save_job(&accepted, OutboxState::Queued)
        .await
        .unwrap();
    accepted
        .record_outcome(
            SendOutcome::Accepted,
            h.clock.now_for_tests(),
            ProviderKind::Generic,
        )
        .unwrap();
    h.store
        .save_job(&accepted, OutboxState::Sending)
        .await
        .unwrap();
    h.store
        .save_folders(
            h.account.id,
            &[
                Folder {
                    name: "INBOX".into(),
                    role: Some(FolderRole::Inbox),
                },
                Folder {
                    name: "Sent".into(),
                    role: Some(FolderRole::Sent),
                },
            ],
        )
        .await
        .unwrap();
    // Any failure of the copy that is not the connection's: here the
    // stored MIME cannot be read.
    h.blobs.delete(accepted.mime_blob).await.unwrap();
    let second = quiet
        .send(Harness::request(h.chat().await, "two"))
        .await
        .unwrap();
    let workers = h.start().await;
    eventually("second job sent", || async {
        job(&h, second).await.is_err()
    })
    .await;
    eventually("copy given up", || async { job(&h, first).await.is_err() }).await;
    workers.shutdown().await;
}
