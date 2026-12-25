//! *Send later* (ADR 0022) in the outbox worker: at its time, after a
//! sleep, too late, and not when Pulse closes.

// Test code: a panic is the failure report.
#![allow(clippy::unwrap_used, missing_docs)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use pulse_core::CoreError;
use pulse_core::OutboxJobId;
use pulse_core::model::{Notice, OutboxJob, OutboxState, ProviderKind, SendProblem, SendingState};
use pulse_core::ports::{OutboxRepo, WorkerControl};
use pulse_sync::Supervisor;
use support::{Harness, eventually, run_for};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// Pulse with a message that goes out in ten hours.
async fn scheduled() -> (Harness, Arc<Supervisor>, OutboxJobId) {
    let h = Harness::new(ProviderKind::Generic).await;
    let workers = h.start().await;
    let mut request = Harness::request(h.chat().await, "Good morning");
    request.send_at = Some(h.ctx.clock.now().plus(HOUR * 10));
    let send = h.send_service(workers.clone());
    let id = send.send(request).await.unwrap();
    run_for(Duration::from_secs(60)).await;
    (h, workers, id)
}

async fn job(h: &Harness, id: OutboxJobId) -> Option<OutboxJob> {
    h.store.outbox_job(id).await.ok()
}

#[tokio::test(start_paused = true)]
async fn it_goes_out_at_its_time() {
    let (h, workers, id) = scheduled().await;
    run_for(HOUR * 10 - Duration::from_secs(70)).await;
    assert_eq!(h.server.sent().len(), 0);
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    run_for(Duration::from_secs(20)).await;
    assert_eq!(h.server.sent().len(), 1);
    workers.shutdown().await;
}

/// Closing sends what waits only for the undo window. This does not.
#[tokio::test(start_paused = true)]
async fn closing_does_not_send_it_early() {
    let (h, workers, id) = scheduled().await;
    let before = job(&h, id).await;
    workers.send_held().await;
    workers.shutdown().await;
    assert_eq!(h.server.sent().len(), 0);
    assert_eq!(job(&h, id).await, before);
}

/// Timers stand still in a sleep: the wake watch resumes the outbox too.
#[tokio::test(start_paused = true)]
async fn after_a_sleep_past_its_time_it_goes_out_within_a_minute() {
    let (h, workers, _) = scheduled().await;
    h.sleep_computer(HOUR * 12);
    run_for(Duration::from_secs(60)).await;
    assert_eq!(h.server.sent().len(), 1);
    workers.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn too_late_it_waits_for_the_user_who_can_still_send_it() {
    let (h, workers, id) = scheduled().await;
    h.sleep_computer(HOUR * 23);
    eventually("given up", || async {
        job(&h, id)
            .await
            .is_some_and(|job| job.has_missed_its_time())
    })
    .await;
    eventually("told", || async { !h.notices.notices().is_empty() }).await;
    assert!(matches!(
        h.notices.notices()[..],
        [Notice::SendProblem {
            problem: SendProblem::Failed,
            ..
        }]
    ));
    assert_eq!(h.server.sent().len(), 0);

    h.send_service(workers.clone()).retry(id).await.unwrap();
    eventually("sent", || async { h.server.sent().len() == 1 }).await;
    workers.shutdown().await;
}

/// Without a network it is as late, and nothing says the account works.
#[tokio::test(start_paused = true)]
async fn offline_past_the_limit_it_is_given_up_too() {
    let (h, workers, id) = scheduled().await;
    h.server.set_offline(true);
    run_for(HOUR * 21).await;
    assert_eq!(job(&h, id).await.unwrap().state, OutboxState::Queued);
    run_for(HOUR * 2).await;
    assert!(job(&h, id).await.unwrap().has_missed_its_time());
    h.server.set_offline(false);
    run_for(HOUR).await;
    assert_eq!(h.server.sent().len(), 0);
    workers.shutdown().await;
}

/// It waits for its time, not for the account: once nothing else does, the
/// user hears no more of the network that was away.
#[tokio::test(start_paused = true)]
async fn it_does_not_keep_an_old_problem_on_the_account() {
    let (h, workers, id) = scheduled().await;
    let account = h.account.id;
    h.server
        .set_smtp_error(Some(CoreError::Network("no answer".into())));
    let send = h.send_service(workers.clone());
    let request = Harness::request(h.chat().await, "Now");
    let now = send.send(request).await.unwrap();
    eventually("offline", || async {
        workers.sending(account) == SendingState::Offline
    })
    .await;
    send.cancel(now).await.unwrap();
    run_for(Duration::from_secs(1)).await;
    assert_eq!(workers.sending(account), SendingState::Ready);
    assert!(job(&h, id).await.is_some());
    workers.shutdown().await;
}
