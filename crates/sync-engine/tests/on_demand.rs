//! On-demand sessions (ADR 0011): run beside the sync worker's IDLE, on a
//! connection of their own that lingers, with a time limit, and end with
//! the account.

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pulse_core::events::EventBus;
use pulse_core::model::{
    AccountActivity, ConversationDeletion, FetchLimits, FolderRole, ProviderKind,
};
use pulse_core::ports::{MailSessions, MessageRepo, OutboxRepo, WorkerControl, on_session};
use pulse_core::services::DeleteService;
use pulse_core::testing::fixtures::OWNER;
use pulse_core::{AccountId, CoreError, CoreResult};
use pulse_sync::Supervisor;
use support::{Harness, eventually, run_for};

/// A started supervisor whose account is idling.
async fn idling(h: &Harness) -> Arc<Supervisor> {
    let supervisor = h.start().await;
    let (watched, id) = (supervisor.clone(), h.account.id);
    eventually("the account idles", || {
        let idle = watched.activity(id) == AccountActivity::Idle;
        async move { idle }
    })
    .await;
    supervisor
}

/// How many messages INBOX has, read on an on-demand session.
async fn count(sessions: &dyn MailSessions, account: AccountId) -> CoreResult<usize> {
    on_session(sessions, account, |session| {
        Box::pin(async move {
            let batch = session
                .fetch_messages("INBOX", 1..=u32::MAX, FetchLimits::per_message(1_000_000))
                .await?;
            Ok(batch.messages.len())
        })
    })
    .await
}

/// A task that sleeps for `duration` on the session.
async fn sleeping(
    sessions: &dyn MailSessions,
    account: AccountId,
    duration: Duration,
) -> CoreResult<()> {
    on_session(sessions, account, move |_| {
        Box::pin(async move {
            tokio::time::sleep(duration).await;
            Ok(())
        })
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn a_task_runs_beside_idle_and_reuses_its_connection() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.deliver("INBOX", "m1@pulse.example", Duration::from_secs(60));
    let supervisor = idling(&h).await;
    let before = h.server.connections();
    assert_eq!(count(&*supervisor, h.account.id).await.unwrap(), 1);
    assert_eq!(supervisor.activity(h.account.id), AccountActivity::Idle);
    assert_eq!(count(&*supervisor, h.account.id).await.unwrap(), 1);
    assert_eq!(
        h.server.connections(),
        before + 1,
        "one connection for both"
    );
    h.deliver("INBOX", "m2@pulse.example", Duration::ZERO);
    eventually("new mail still arrives through IDLE", || {
        let arrived = h.ids().len() == 2;
        async move { arrived }
    })
    .await;
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_connection_closes_after_the_linger_time() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let before = h.server.connections();
    count(&*supervisor, h.account.id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(31)).await;
    count(&*supervisor, h.account.id).await.unwrap();
    assert_eq!(h.server.connections(), before + 2, "a new connection");
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_task_past_its_time_limit_fails_and_the_next_one_works() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let before = h.server.connections();
    let result = sleeping(&*supervisor, h.account.id, Duration::from_secs(3600)).await;
    assert!(matches!(result, Err(CoreError::Network(_))), "{result:?}");
    assert_eq!(count(&*supervisor, h.account.id).await.unwrap(), 0);
    assert_eq!(
        h.server.connections(),
        before + 2,
        "the timed-out connection was dropped"
    );
    supervisor.shutdown().await;
}

/// Tasks come in bursts: a refused sign-in is not repeated for each, which
/// could get the account locked. A while later it is tried again.
#[tokio::test(start_paused = true)]
async fn a_refused_sign_in_is_not_repeated_at_once() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let before = h.server.connections();
    h.server
        .fail_next_connection(CoreError::Auth("refused".into()));
    for _ in 0..3 {
        let result = count(&*supervisor, h.account.id).await;
        assert!(matches!(result, Err(CoreError::Auth(_))), "{result:?}");
    }
    assert_eq!(h.server.connections(), before);
    tokio::time::sleep(Duration::from_secs(61)).await;
    assert_eq!(count(&*supervisor, h.account.id).await.unwrap(), 0);
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stopping_the_account_ends_its_tasks() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let id = h.account.id;
    let (first, second) = (supervisor.clone(), supervisor.clone());
    let running = tokio::spawn(async move { sleeping(&*first, id, Duration::from_secs(50)).await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    let queued = tokio::spawn(async move { count(&*second, id).await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    supervisor.stop_account(id).await.unwrap();
    let running = running.await.unwrap();
    assert!(matches!(running, Err(CoreError::Network(_))), "{running:?}");
    let queued = queued.await.unwrap();
    assert!(matches!(queued, Err(CoreError::Network(_))), "{queued:?}");
    let after = count(&*supervisor, id).await;
    assert!(matches!(after, Err(CoreError::Validation(_))), "{after:?}");

    supervisor.start_account(id).await.unwrap();
    let during = supervisor.clone();
    let running =
        tokio::spawn(async move { sleeping(&*during, id, Duration::from_secs(50)).await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    supervisor.shutdown().await;
    let running = running.await.unwrap();
    assert!(matches!(running, Err(CoreError::Network(_))), "{running:?}");
    let after = count(&*supervisor, id).await;
    assert!(matches!(after, Err(CoreError::Validation(_))), "{after:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_or_unknown_account_runs_nothing() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = h.start().await;
    supervisor.stop_account(h.account.id).await.unwrap();
    let before = h.server.connections();
    for account in [h.account.id, AccountId::new()] {
        let result = count(&*supervisor, account).await;
        assert!(
            matches!(result, Err(CoreError::Validation(_))),
            "{result:?}"
        );
    }
    assert_eq!(h.server.connections(), before);
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_panicking_task_is_reported_and_the_worker_goes_on() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let result = on_session(&*supervisor, h.account.id, |_| {
        Box::pin(async move {
            if true {
                panic!("a task panics");
            }
            Ok(())
        })
    })
    .await;
    assert!(matches!(result, Err(CoreError::Protocol(_))), "{result:?}");
    assert_eq!(count(&*supervisor, h.account.id).await.unwrap(), 0);
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn a_task_whose_caller_left_is_skipped() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    let id = h.account.id;
    let holder = supervisor.clone();
    let first = tokio::spawn(async move { sleeping(&*holder, id, Duration::from_secs(10)).await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    let ran = Arc::new(AtomicBool::new(false));
    let (flag, waiter) = (ran.clone(), supervisor.clone());
    let abandoned = tokio::spawn(async move {
        on_session(&*waiter, id, move |_| {
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        })
        .await
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    abandoned.abort();
    let _ = abandoned.await;
    first.await.unwrap().unwrap();
    assert_eq!(count(&*supervisor, id).await.unwrap(), 0);
    assert!(!ran.load(Ordering::SeqCst), "the abandoned task never ran");
    supervisor.shutdown().await;
}

/// A connection whose linger ran out is closing, and its logout hangs.
async fn closing_with_a_hung_logout(h: &Harness, supervisor: &Supervisor) {
    count(supervisor, h.account.id).await.unwrap();
    h.server.hang_next_logout();
    tokio::time::sleep(Duration::from_secs(31)).await;
}

#[tokio::test(start_paused = true)]
async fn a_hung_logout_after_the_linger_does_not_block_the_queue() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    closing_with_a_hung_logout(&h, &supervisor).await;

    let next = tokio::time::timeout(Duration::from_secs(60), count(&*supervisor, h.account.id));

    assert_eq!(next.await.expect("served").unwrap(), 0);
    supervisor.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn stopping_during_a_hung_logout_ends_at_once() {
    let h = Harness::new(ProviderKind::Generic).await;
    let supervisor = idling(&h).await;
    closing_with_a_hung_logout(&h, &supervisor).await;
    let started = h.clock_elapsed();

    supervisor.stop_account(h.account.id).await.unwrap();

    let took = h.clock_elapsed() - started;
    assert!(took < Duration::from_secs(1), "{took:?}");
    supervisor.shutdown().await;
}

/// A message just sent is in Sent on the server, but sync has not seen it
/// there yet: deleting its chat moves that copy too, so the chat does not
/// come back with the next sync.
#[tokio::test(start_paused = true)]
async fn a_chat_deleted_right_after_sending_stays_deleted() {
    let h = Harness::new(ProviderKind::Generic).await;
    h.server.add_folder(OWNER, "Trash", Some(FolderRole::Trash));
    let supervisor = idling(&h).await;
    let chat = h.chat().await;
    let send = h.send_service(supervisor.clone());
    let job = send.send(Harness::request(chat, "Hi Anna")).await.unwrap();
    eventually("the send is done", || async {
        h.store.outbox_job(job).await.is_err()
    })
    .await;
    assert_eq!(h.server.raw_messages(OWNER, "Sent").len(), 1);
    let sent = h.messages()[0].id;
    let known = h.store.message_locations(sent).await.unwrap();
    assert!(known.is_empty(), "sync has not seen the copy yet");

    let deletes = DeleteService::new(
        h.store.clone(),
        h.blobs.clone(),
        supervisor.clone(),
        EventBus::new(EventBus::DEFAULT_CAPACITY),
    );
    let outcome = deletes.delete_conversation(chat).await.unwrap();

    assert_eq!(outcome, ConversationDeletion::Deleted);
    assert!(h.server.raw_messages(OWNER, "Sent").is_empty());
    assert_eq!(h.server.raw_messages(OWNER, "Trash").len(), 1);
    supervisor.sync_now(None);
    run_for(Duration::from_secs(60)).await;
    assert!(h.messages().is_empty(), "the chat came back");
    supervisor.shutdown().await;
}
