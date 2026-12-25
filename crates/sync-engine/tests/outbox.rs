//! The outbox worker against the in-memory server and store (spec §5,
//! ADR 0004): every send outcome, reconciliation, recovery after a crash.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::CoreEvent;
use pulse_core::model::{
    FolderRole, MessageStatus, Notice, OutboxJob, OutboxState, ProviderKind, SendOutcome,
    SendProblem, SendingState, Settings,
};
use pulse_core::ports::{
    AccountRepo, DraftRepo, MessageRepo, OutboxRepo, SettingsRepo, SyncStateRepo, WorkerControl,
};
use pulse_core::services::SendService;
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

/// Sends "Hi Anna" as the app does, with *undo send* on.
async fn send_held(h: &Harness, workers: &Arc<Supervisor>) -> OutboxJobId {
    h.store.save_settings(&Settings::default()).await.unwrap();
    h.send_service(workers.clone())
        .send(Harness::request(h.chat().await, "Hi Anna"))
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

/// *Send again* on a message that did arrive: it shows as sent, and nobody
/// gets it twice. One that did not arrive goes out (audit 2026-12-23,
/// item 5).
#[tokio::test(start_paused = true)]
async fn sending_again_looks_into_sent_first() {
    for arrived in [true, false] {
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
        if arrived {
            let header = job(&h, id).await.unwrap().message_id_header;
            let copy = FakeMimeCodec::mail(&header, OWNER, &[PEER], 0);
            h.server.deliver(OWNER, "Sent", &copy, None);
        }
        h.send_service(workers.clone()).retry(id).await.unwrap();
        eventually("done", || async { job(&h, id).await.is_err() }).await;
        assert_eq!(status(&h, id).await, MessageStatus::Sent);
        assert_eq!(inbox_of_anna(&h), usize::from(!arrived));
        workers.shutdown().await;
    }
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
    pulse_core::testing::delete_whole(h.store.as_ref(), h.account.id, 500)
        .await
        .unwrap();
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

/// A started account whose SMTP server cannot be reached holds several
/// batches of due jobs, all older than the owner's: the owner's job
/// must go out in the next pass, not wait for the other account's
/// pauses (review C-1).
#[tokio::test(start_paused = true)]
async fn an_account_that_cannot_send_does_not_hold_up_others() {
    use pulse_core::ports::ConversationRepo;
    use pulse_core::testing::fixtures::{account_at, mailbox};
    let h = Harness::new(ProviderKind::Generic).await;
    // Ben's SMTP server is unreachable: every send fails with `Network`.
    let mut other = account_at("ben@pulse.example");
    other.smtp.host = "smtp.pulse.invalid".into();
    h.store.insert_account(&other).await.unwrap();
    h.ctx
        .credentials
        .save_password(&other, &pulse_core::Secret::from("ben-pw".to_owned()))
        .await
        .unwrap();
    let ben_chat = h
        .store
        .open_direct(other.id, &mailbox(PEER, None), START)
        .await
        .unwrap();
    let quiet = h.send_service(Arc::new(RecordingWorkers::new()));
    for n in 0..3 * h.ctx.settings.outbox_batch {
        quiet
            .send(Harness::request(ben_chat.id, &format!("from ben {n}")))
            .await
            .unwrap();
    }
    let workers = Supervisor::start(h.ctx.clone());
    workers.start_account(other.id).await.unwrap();
    workers.start_account(h.account.id).await.unwrap();
    // Ben's first attempt fails and pauses his account.
    run_for(Duration::from_secs(1)).await;
    // Queued without a wake-up: it must go out in the next pass, which
    // also tries Ben's account again.
    let queued_at = h.clock_elapsed();
    let mine = quiet
        .send(Harness::request(h.chat().await, "Hi Anna"))
        .await
        .unwrap();
    eventually("owner's job sent", || async {
        job(&h, mine).await.is_err()
    })
    .await;
    let waited = h.clock_elapsed() - queued_at;
    assert!(
        waited <= h.ctx.settings.retry_first,
        "sent after {waited:?}"
    );
    workers.shutdown().await;
}

/// `outbox_batch` jobs whose messages cannot be read are skipped without
/// using up an attempt, and moved later, so the job queued after them
/// still goes out (review C-1).
#[tokio::test(start_paused = true)]
async fn jobs_that_cannot_be_read_do_not_hold_up_the_rest() {
    let h = Harness::new(ProviderKind::Generic).await;
    let quiet = h.send_service(Arc::new(RecordingWorkers::new()));
    let chat = h.chat().await;
    let mut stuck = Vec::new();
    for n in 0..h.ctx.settings.outbox_batch {
        let id = quiet
            .send(Harness::request(chat, &format!("damaged {n}")))
            .await
            .unwrap();
        h.store
            .fail_message_reads(job(&h, id).await.unwrap().message_id);
        stuck.push(id);
    }
    // The damaged jobs are the oldest.
    run_for(Duration::from_secs(1)).await;
    let mine = quiet.send(Harness::request(chat, "Hi Anna")).await.unwrap();
    let workers = h.start().await;
    eventually("the readable job sent", || async {
        job(&h, mine).await.is_err()
    })
    .await;
    assert!(
        h.clock_elapsed() < Duration::from_secs(60),
        "sent after {:?}",
        h.clock_elapsed()
    );
    let now = h.clock.now_for_tests();
    for id in stuck {
        let job = job(&h, id).await.unwrap();
        assert_eq!(job.state, OutboxState::Queued);
        assert_eq!(job.attempts, 0);
        assert!(job.next_attempt_at.is_some_and(|at| at > now), "{job:?}");
    }
    workers.shutdown().await;
}

/// A send that hangs (the server never answers) holds up `stop_account`
/// for at most `stop_grace`, so deleting the account cannot hang; the
/// job stays `Sending`, which the store's delete guard respects
/// (review M-1).
#[tokio::test(start_paused = true)]
async fn stop_account_waits_for_a_hung_send_only_so_long() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.hold_sends(true);
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("sending", || async {
        job(&h, id).await.unwrap().state == OutboxState::Sending
    })
    .await;
    let grace = h.ctx.settings.stop_grace;
    let stopped = tokio::time::timeout(2 * grace, workers.stop_account(h.account.id)).await;
    assert!(stopped.is_ok(), "stop_account hung");
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Sending);
    workers.shutdown().await;
}

/// The outbox task aborted by `shutdown` in the middle of a send no
/// longer leaves its account marked busy: `stop_account` returns at once
/// (review M-1).
#[tokio::test(start_paused = true)]
async fn an_aborted_send_does_not_leave_its_account_busy() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.hold_sends(true);
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("sending", || async {
        job(&h, id).await.unwrap().state == OutboxState::Sending
    })
    .await;
    workers.shutdown().await;
    let stopped =
        tokio::time::timeout(Duration::from_secs(1), workers.stop_account(h.account.id)).await;
    assert!(stopped.is_ok(), "the aborted send left the account busy");
}

/// The user stops a send while the server takes its time: the message is
/// back in the draft at once, nobody gets it, and no notice pops up.
#[tokio::test(start_paused = true)]
async fn a_send_stopped_in_time_returns_to_the_draft() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.hold_sends(true);
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("sending", || async {
        job(&h, id).await.unwrap().state == OutboxState::Sending
    })
    .await;
    let send = h.send_service(workers.clone());
    let cancelled = tokio::time::timeout(Duration::from_secs(1), send.cancel(id)).await;
    cancelled.expect("the stop waited for the server").unwrap();

    assert!(matches!(job(&h, id).await, Err(CoreError::NotFound(_))));
    let draft = h.store.draft(h.chat().await).await.unwrap().unwrap();
    assert_eq!(draft.body_text, "Hi Anna");
    h.server.hold_sends(false);
    run_for(Duration::from_secs(3600)).await;
    assert_eq!(inbox_of_anna(&h), 0);
    assert!(h.notices.notices().is_empty());
    workers.shutdown().await;
}

/// The disk is full when the user stops a send: it is stored later, and
/// even then no notice tells the user of their own doing.
#[tokio::test(start_paused = true)]
async fn a_stop_stored_late_is_still_no_news() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.hold_sends(true);
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("sending", || async {
        job(&h, id).await.unwrap().state == OutboxState::Sending
    })
    .await;
    h.store.fail_job_saves(true);
    let send = h.send_service(workers.clone());
    assert!(send.cancel(id).await.is_err());
    h.store.fail_job_saves(false);
    eventually("stored", || async {
        job(&h, id).await.unwrap().state == OutboxState::Failed
    })
    .await;
    assert!(h.notices.notices().is_empty());
    workers.shutdown().await;
}

/// Once the end of the message is out, the server may have it: the send
/// goes on and the message stays in the chat.
#[tokio::test(start_paused = true)]
async fn a_complete_send_cannot_be_stopped() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.hold_answers(true);
    let mut events = h.events.subscribe();
    let id = queue(&h).await;
    let workers = h.start().await;
    let whole = async {
        loop {
            if let Some(CoreEvent::OutboxProgress { job, sent, total }) = events.recv().await
                && sent == total
            {
                return job;
            }
        }
    };
    let whole = tokio::time::timeout(Duration::from_secs(60), whole).await;
    assert_eq!(whole.expect("the whole message is reported"), id);

    let send = h.send_service(workers.clone());
    let cancelled = tokio::time::timeout(Duration::from_secs(1), send.cancel(id)).await;
    let refused = cancelled.expect("cancel waited for the server");
    assert!(matches!(refused, Err(CoreError::Validation(_))));
    h.server.hold_answers(false);
    eventually("sent", || async { job(&h, id).await.is_err() }).await;
    assert_eq!(inbox_of_anna(&h), 1);
    assert_eq!(status(&h, id).await, MessageStatus::Sent);
    workers.shutdown().await;
}

/// Refused credentials pause the account's outbox for `retry_max`, as
/// they pause its sync: retrying a refused sign-in every few seconds can
/// get the account locked by its provider (review M-3).
#[tokio::test(start_paused = true)]
async fn refused_credentials_pause_sending_for_long() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.ctx
        .credentials
        .save_password(&h.account, &pulse_core::Secret::from("wrong".to_owned()))
        .await
        .unwrap();
    queue(&h).await;
    let workers = h.start().await;
    run_for(h.ctx.settings.retry_max / 2).await;
    assert_eq!(h.server.send_attempts(), 1);
    workers.shutdown().await;
}

/// IMAP works, SMTP refuses: the account says so while its mail waits, and
/// signing in again (`sync_now`) sends it at once instead of after
/// `retry_max` (audit 2026-12-23, item 1).
#[tokio::test(start_paused = true)]
async fn mail_that_cannot_go_out_shows_on_the_account_until_it_does() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server
        .set_smtp_error(Some(CoreError::Auth("refused".into())));
    let id = queue(&h).await;
    let workers = h.start().await;
    let account = h.account.id;
    assert_eq!(workers.sending(account), SendingState::Ready);
    let mut events = h.events.subscribe();
    eventually("refused", || async {
        workers.sending(account) == SendingState::NeedsSignIn
    })
    .await;
    let mut announced = false;
    while let Some(event) = events.try_recv() {
        announced |= event == CoreEvent::AccountStateChanged { account };
    }
    assert!(announced);
    let waiting = job(&h, id).await.unwrap();
    assert_eq!(waiting.state, OutboxState::Queued);
    assert!(waiting.last_error.is_some(), "the message says it waits");

    h.server.set_smtp_error(None);
    workers.wake_outbox();
    run_for(Duration::from_secs(1)).await;
    assert!(job(&h, id).await.is_ok(), "the pause protects the account");
    workers.sync_now(Some(account));
    run_for(h.ctx.settings.retry_first * 2).await;
    assert!(job(&h, id).await.is_err(), "sent without waiting it out");
    assert_eq!(workers.sending(account), SendingState::Ready);
    workers.shutdown().await;
}

/// The user takes back the only message that waited: nothing waits.
#[tokio::test(start_paused = true)]
async fn an_account_with_nothing_to_send_shows_no_sending_problem() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server
        .set_smtp_error(Some(CoreError::Network("no answer".into())));
    let id = queue(&h).await;
    let workers = h.start().await;
    let account = h.account.id;
    eventually("offline", || async {
        workers.sending(account) == SendingState::Offline
    })
    .await;
    h.send_service(workers.clone()).cancel(id).await.unwrap();
    run_for(Duration::from_secs(1)).await;
    assert_eq!(workers.sending(account), SendingState::Ready);
    workers.shutdown().await;
}

/// Pulse shuts down while a send still waits for its credentials (a
/// keychain prompt, an OAuth refresh): nothing reached the server, so the
/// job stays `Queued` and is sent normally after the restart, instead of
/// being left `Sending`, which a restart turns `Uncertain` (review M-8).
#[tokio::test(start_paused = true)]
async fn a_shutdown_before_the_server_was_reached_keeps_the_job_queued() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.secrets.hold_reads(true);
    let id = queue(&h).await;
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    workers.shutdown().await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    assert!(h.server.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_permanent_failure_notifies() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server
        .push_send_outcome(SendOutcome::Permanent("no such user".into()));
    let id = queue(&h).await;
    let workers = h.start().await;
    eventually("failed", || async {
        job(&h, id)
            .await
            .is_ok_and(|j| j.state == OutboxState::Failed)
    })
    .await;
    eventually("notified", || async { !h.notices.notices().is_empty() }).await;
    assert!(matches!(
        h.notices.notices()[..],
        [Notice::SendProblem {
            problem: SendProblem::Failed,
            ..
        }]
    ));
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_send_notifies_as_uncertain() {
    let h = Harness::new(ProviderKind::Generic).await;
    let id = queue(&h).await;
    let mut crashed = job(&h, id).await.unwrap();
    crashed.start_sending().unwrap();
    h.store
        .save_job(&crashed, OutboxState::Queued)
        .await
        .unwrap();
    let workers = h.start().await;
    eventually("notified", || async { !h.notices.notices().is_empty() }).await;
    assert!(matches!(
        h.notices.notices()[..],
        [Notice::SendProblem {
            problem: SendProblem::Uncertain,
            ..
        }]
    ));
    workers.shutdown().await;
}

/// A panic in the middle of a send (the job is `Sending`) kills the
/// outbox worker; the supervisor starts a new one, which recovers the job
/// as `Uncertain` (never sends it again) and sends later mail as usual.
#[tokio::test(start_paused = true)]
async fn an_outbox_worker_that_panics_mid_send_is_restarted_and_never_sends_twice() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.panic_next_send();
    let first = queue(&h).await;
    let workers = h.start().await;
    eventually("uncertain after a restart", || async {
        job(&h, first)
            .await
            .is_ok_and(|j| j.state == OutboxState::Uncertain)
    })
    .await;
    assert_eq!(inbox_of_anna(&h), 0);
    let send = h.send_service(workers.clone());
    let second = send
        .send(Harness::request(h.chat().await, "Again"))
        .await
        .unwrap();
    eventually("later mail sent", || async {
        job(&h, second).await.is_err()
    })
    .await;
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(inbox_of_anna(&h), 1, "the uncertain one is never re-sent");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_message_goes_out_after_the_undo_window() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    let id = send_held(&h, &workers).await;
    run_for(SendService::UNDO_WINDOW - Duration::from_millis(100)).await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    assert_eq!(inbox_of_anna(&h), 0);
    run_for(Duration::from_secs(1)).await;
    assert_eq!(inbox_of_anna(&h), 1, "nothing else had to wake the worker");
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn closing_sends_a_held_message_at_once() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    let id = send_held(&h, &workers).await;
    let asked = h.clock_elapsed();
    workers.send_held().await;
    assert!(h.clock_elapsed() - asked < Duration::from_secs(1));
    assert_eq!(inbox_of_anna(&h), 1);
    workers.shutdown().await;
    let left = job(&h, id).await.map(|job| job.state);
    assert!(
        matches!(left, Err(_) | Ok(OutboxState::Accepted)),
        "{left:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn closing_offline_keeps_a_held_message_for_the_next_start() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    let id = send_held(&h, &workers).await;
    h.server.set_offline(true);
    let asked = h.clock_elapsed();
    workers.send_held().await;
    assert!(
        h.clock_elapsed() - asked < Duration::from_secs(1),
        "a server that is not there is not waited for"
    );
    workers.shutdown().await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);

    h.server.set_offline(false);
    let workers = h.start().await;
    eventually("sent", || async { inbox_of_anna(&h) == 1 }).await;
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn closing_on_a_network_that_hangs_leaves_no_doubt_about_a_held_message() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    let first = send_held(&h, &workers).await;
    let second = send_held(&h, &workers).await;
    h.server.hold_sends(true);
    workers.send_held().await;
    workers.shutdown().await;
    for id in [first, second] {
        assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    }

    h.server.hold_sends(false);
    let workers = h.start().await;
    eventually("both sent", || async { inbox_of_anna(&h) == 2 }).await;
    run_for(Duration::from_secs(3_600)).await;
    assert_eq!(inbox_of_anna(&h), 2);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn closing_does_not_wait_for_an_account_without_its_password() {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    run_for(Duration::from_secs(1)).await;
    let id = send_held(&h, &workers).await;
    h.secrets.set_denied(true);
    let asked = h.clock_elapsed();
    workers.send_held().await;
    assert!(h.clock_elapsed() - asked < Duration::from_secs(1));
    workers.shutdown().await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
}
