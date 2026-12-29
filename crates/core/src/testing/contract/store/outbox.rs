//! Outbox cases of the [`Store`] contract (spec §5).

use super::setup;
use crate::model::{
    Account, Category, Direction, FiledMessage, MessageStatus, OutboxJob, OutboxState,
    ProviderKind, Reminder, SendOutcome,
};
use crate::ports::{QueuedSend, Store};
use crate::testing::delete_whole;
use crate::testing::fixtures::{OWNER, account_at, batch, incoming, mailbox};
use crate::views::ChatListQuery;
use crate::{AccountId, BlobId, CoreError, MessageId, OutboxJobId, Timestamp};

/// A message from the account owner to Anna, sent at `at` milliseconds.
pub(super) fn send(account: &Account, id: &str, at: i64) -> QueuedSend {
    let message = incoming(id, account.address.as_str(), &["anna@pulse.example"], at);
    QueuedSend {
        account_id: account.id,
        message: FiledMessage::new(&account.own_addresses(), message),
        mime_blob: BlobId::new(),
        now: Timestamp::from_millis(at),
        due: Timestamp::from_millis(at),
        send_at: None,
        clears_draft: None,
        typed: None,
    }
}

/// Saves `job` after moving it out of `Queued`.
pub(super) async fn start(store: &dyn Store, job: &mut OutboxJob) {
    job.start_sending().unwrap();
    store.save_job(job, OutboxState::Queued).await.unwrap();
}

/// A message the user may still take back is due later; everything else
/// about it is as if it were due now.
pub async fn a_held_message_is_due_later(store: &dyn Store) {
    let account = setup(store).await;
    let mut held = send(&account, "held@pulse.example", 5_000);
    held.due = Timestamp::from_millis(10_000);
    let job = store.enqueue(&held).await.unwrap();
    assert_eq!(job.created_at, held.now);
    assert_eq!(job.next_attempt_at, Some(held.due));
    assert_eq!(store.outbox_job(job.id).await.unwrap(), job);
    let due = async |at| {
        let now = Timestamp::from_millis(at);
        store.due_jobs(now, 10, &[account.id]).await.unwrap()
    };
    assert_eq!(due(9_999).await, []);
    assert_eq!(due(10_000).await, [job]);
}

/// A message for later stands where it was written until its time has come,
/// then at that time; a retry forgets the time, the message stays there.
pub async fn a_scheduled_message_moves_to_its_time(store: &dyn Store) {
    let account = setup(store).await;
    let (written, chosen) = (
        Timestamp::from_millis(5_000),
        Timestamp::from_millis(90_000),
    );
    let mut later = send(&account, "later@pulse.example", 5_000);
    (later.due, later.send_at) = (chosen, Some(chosen));
    let mut job = store.enqueue(&later).await.unwrap();
    assert_eq!(job.send_at, Some(chosen));
    assert_eq!(store.outbox_job(job.id).await.unwrap(), job);
    let dates = async || {
        let message = store.message(job.message_id).await.unwrap();
        let chat = store.conversation(message.conversation_id).await.unwrap();
        (message.date, chat.last_message_at.unwrap())
    };
    assert_eq!(dates().await, (written, written));

    let mut missed = job.clone();
    missed.miss().unwrap();
    store.save_job(&missed, OutboxState::Queued).await.unwrap();
    assert_eq!(store.outbox_job(job.id).await.unwrap(), missed);
    assert_eq!(dates().await, (chosen, chosen));

    missed
        .retry_by_user(Timestamp::from_millis(99_000))
        .unwrap();
    store.save_job(&missed, OutboxState::Failed).await.unwrap();
    job = store.outbox_job(job.id).await.unwrap();
    assert_eq!(job.send_at, None);
    start(store, &mut job).await;
    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.date, chosen);
}

/// A reminder that came before the message went out has done its work, as
/// if the message had been written then; one that did not go out changes
/// nothing.
pub async fn a_scheduled_message_answers_a_reminder_when_it_goes_out(store: &dyn Store) {
    let account = setup(store).await;
    let at = Timestamp::from_millis;
    let mut later = send(&account, "later@pulse.example", 5_000);
    (later.due, later.send_at) = (at(90_000), Some(at(90_000)));
    let mut job = store.enqueue(&later).await.unwrap();
    let chat = job.conversation_id;
    let reminder = Reminder::new(at(60_000), at(6_000));
    store.set_reminder(chat, reminder).await.unwrap();
    store.bring_back_due(at(60_000)).await.unwrap();
    let reminded = async || {
        let chat = store.conversation(chat).await.unwrap();
        chat.reminder.is_some()
    };
    start(store, &mut job).await;
    assert!(reminded().await, "not out yet");
    job.record_outcome(SendOutcome::Accepted, at(90_000), ProviderKind::Generic)
        .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();
    assert!(!reminded().await);
}

/// The message appears at once, `Sending`, in its chat, with a queued job
/// that is due now.
pub async fn enqueue_files_the_message_as_sending(store: &dyn Store) {
    let account = setup(store).await;
    let queued = send(&account, "out1@pulse.example", 5_000);
    let job = store.enqueue(&queued).await.unwrap();

    assert_eq!(job.state, OutboxState::Queued);
    assert_eq!(job.next_attempt_at, Some(queued.now));
    assert_eq!(job.mime_blob, queued.mime_blob);
    assert_eq!(job.message_id_header, "out1@pulse.example");
    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Sending);
    assert_eq!(message.direction, Direction::Outgoing);
    assert_eq!(message.conversation_id, job.conversation_id);
    let chats = store
        .chat_list(&ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    assert_eq!(chats[0].last_status, Some(MessageStatus::Sending));

    assert_eq!(store.outbox_job(job.id).await.unwrap(), job);
    assert_eq!(
        store.job_for_message(job.message_id).await.unwrap(),
        Some(job)
    );
    assert_eq!(store.job_for_message(MessageId::new()).await.unwrap(), None);
    assert!(matches!(
        store.outbox_job(OutboxJobId::new()).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Incoming mail, a Message-ID already stored and an unknown account are
/// refused, and nothing is queued.
pub async fn enqueue_rejects_what_cannot_be_sent(store: &dyn Store) {
    let account = setup(store).await;
    let first = send(&account, "out1@pulse.example", 1_000);
    store.enqueue(&first).await.unwrap();
    assert!(matches!(
        store.enqueue(&first).await,
        Err(CoreError::Validation(_))
    ));

    let received = incoming("in1@pulse.example", "anna@pulse.example", &[OWNER], 2_000);
    let wrong_way = QueuedSend {
        message: FiledMessage::new(&account.own_addresses(), received),
        ..first.clone()
    };
    assert!(matches!(
        store.enqueue(&wrong_way).await,
        Err(CoreError::Validation(_))
    ));
    let nobody = QueuedSend {
        account_id: AccountId::new(),
        ..send(&account, "out2@pulse.example", 3_000)
    };
    assert!(matches!(
        store.enqueue(&nobody).await,
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(
        store
            .jobs_in_state(OutboxState::Queued)
            .await
            .unwrap()
            .len(),
        1
    );
}

/// `save_job` only overwrites the state it expects, and the message's
/// status follows the job.
pub async fn save_job_is_compare_and_set(store: &dyn Store) {
    let account = setup(store).await;
    let mut job = store
        .enqueue(&send(&account, "out1@pulse.example", 1_000))
        .await
        .unwrap();
    start(store, &mut job).await;
    assert_eq!(store.outbox_job(job.id).await.unwrap(), job);

    // A second writer that still believes the job is queued loses.
    assert!(matches!(
        store.save_job(&job, OutboxState::Queued).await,
        Err(CoreError::Validation(_))
    ));

    let later = Timestamp::from_millis(2_000);
    job.record_outcome(
        SendOutcome::Unknown("connection reset".into()),
        later,
        ProviderKind::Gmail,
    )
    .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();
    assert_eq!(store.outbox_job(job.id).await.unwrap(), job);
    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Uncertain);

    job.record_reconcile(true, later).unwrap();
    store.save_job(&job, OutboxState::Uncertain).await.unwrap();
    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Sent);

    let missing = OutboxJob {
        id: OutboxJobId::new(),
        ..job
    };
    assert!(matches!(
        store.save_job(&missing, OutboxState::Uncertain).await,
        Err(CoreError::NotFound(_))
    ));
}

/// A job saved in a state no operation leads to is refused, even when the
/// stored state matches `expected`, and nothing changes.
pub async fn save_job_rejects_moves_the_state_machine_forbids(store: &dyn Store) {
    let account = setup(store).await;
    let queued = store
        .enqueue(&send(&account, "out1@pulse.example", 1_000))
        .await
        .unwrap();

    // Queued -> Accepted skips sending: the mail was never handed over.
    let skipped = OutboxJob {
        state: OutboxState::Accepted,
        ..queued.clone()
    };
    assert!(matches!(
        store.save_job(&skipped, OutboxState::Queued).await,
        Err(CoreError::Validation(_))
    ));
    assert_eq!(store.outbox_job(queued.id).await.unwrap(), queued);
    let message = store.message(queued.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Sending);

    // Accepted is final: nothing may queue the mail again.
    let mut sent = queued.clone();
    start(store, &mut sent).await;
    sent.record_outcome(
        SendOutcome::Accepted,
        queued.created_at,
        ProviderKind::Generic,
    )
    .unwrap();
    store.save_job(&sent, OutboxState::Sending).await.unwrap();
    let again = OutboxJob {
        state: OutboxState::Queued,
        ..sent.clone()
    };
    assert!(matches!(
        store.save_job(&again, OutboxState::Accepted).await,
        Err(CoreError::Validation(_))
    ));
    assert_eq!(store.outbox_job(sent.id).await.unwrap(), sent);
}

/// The worker's queries: due jobs in schedule order, jobs by state, and
/// the next wake-up time.
pub async fn the_worker_finds_due_and_scheduled_jobs(store: &dyn Store) {
    let account = setup(store).await;
    assert_eq!(store.next_attempt_at(&[account.id]).await.unwrap(), None);
    let mut jobs = Vec::new();
    for (id, at) in [
        ("late@pulse.example", 3_000),
        ("early@pulse.example", 1_000),
        ("mid@pulse.example", 2_000),
    ] {
        jobs.push(store.enqueue(&send(&account, id, at)).await.unwrap());
    }
    let headers = |jobs: Vec<OutboxJob>| -> Vec<String> {
        jobs.into_iter().map(|job| job.message_id_header).collect()
    };

    let at = |millis| Timestamp::from_millis(millis);
    assert_eq!(
        headers(store.due_jobs(at(2_500), 10, &[account.id]).await.unwrap()),
        ["early@pulse.example", "mid@pulse.example"]
    );
    assert_eq!(
        headers(store.due_jobs(at(9_000), 1, &[account.id]).await.unwrap()),
        ["early@pulse.example"]
    );
    assert_eq!(
        store.next_attempt_at(&[account.id]).await.unwrap(),
        Some(at(1_000))
    );

    // The earliest job goes out; it is no longer due or scheduled.
    start(store, &mut jobs[1]).await;
    assert_eq!(
        headers(store.jobs_in_state(OutboxState::Sending).await.unwrap()),
        ["early@pulse.example"]
    );
    assert_eq!(
        headers(store.jobs_in_state(OutboxState::Queued).await.unwrap()),
        ["mid@pulse.example", "late@pulse.example"]
    );
    assert_eq!(
        headers(store.due_jobs(at(9_000), 10, &[account.id]).await.unwrap()),
        ["mid@pulse.example", "late@pulse.example"]
    );
    assert_eq!(
        store.next_attempt_at(&[account.id]).await.unwrap(),
        Some(at(2_000))
    );
}

/// Due jobs and wake-up times are limited to the accounts the worker may
/// work on: a stopped account's jobs never fill a batch or wake the
/// worker. Jobs are counted per account and state.
pub async fn due_jobs_are_limited_to_the_given_accounts(store: &dyn Store) {
    let account = setup(store).await;
    let other = account_at("second@pulse.example");
    store.insert_account(&other).await.unwrap();
    let mine = store
        .enqueue(&send(&account, "mine@pulse.example", 2_000))
        .await
        .unwrap();
    for (n, at) in [(1, 500), (2, 600)] {
        let mut queued = send(&other, &format!("theirs{n}@pulse.example"), at);
        queued.message = FiledMessage::new(
            &other.own_addresses(),
            incoming(
                &format!("theirs{n}@pulse.example"),
                other.address.as_str(),
                &["anna@pulse.example"],
                at,
            ),
        );
        store.enqueue(&queued).await.unwrap();
    }
    let now = Timestamp::from_millis(9_000);
    let due = store.due_jobs(now, 1, &[account.id]).await.unwrap();
    assert_eq!(due, vec![mine.clone()]);
    assert_eq!(store.due_jobs(now, 10, &[]).await.unwrap(), Vec::new());
    assert_eq!(
        store
            .due_jobs(now, 10, &[account.id, other.id])
            .await
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        store.next_attempt_at(&[account.id]).await.unwrap(),
        Some(Timestamp::from_millis(2_000))
    );
    assert_eq!(store.next_attempt_at(&[]).await.unwrap(), None);
    assert_eq!(
        store
            .count_jobs(other.id, OutboxState::Queued)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        store
            .count_jobs(account.id, OutboxState::Uncertain)
            .await
            .unwrap(),
        0
    );
}

/// A sent message keeps its Bcc list (the MIME does not hold it), in
/// order, apart from `To` and `Cc`.
pub async fn the_local_copy_keeps_its_bcc(store: &dyn Store) {
    let account = setup(store).await;
    let mut queued = send(&account, "bcc1@pulse.example", 1_000);
    let mut message = incoming("bcc1@pulse.example", OWNER, &["anna@pulse.example"], 1_000);
    message.bcc = vec![
        mailbox("dana@pulse.example", Some("Dana")),
        mailbox("eve@pulse.example", None),
    ];
    queued.message = FiledMessage::new(&account.own_addresses(), message.clone());
    let job = store.enqueue(&queued).await.unwrap();
    let stored = store.message(job.message_id).await.unwrap();
    assert_eq!(stored.bcc, message.bcc);
    assert_eq!(stored.to, message.to);
    assert!(stored.cc.is_empty());
}

/// Only a sent job can be removed; its blob comes back and the message
/// stays, `Sent`.
pub async fn remove_job_only_after_sending(store: &dyn Store) {
    let account = setup(store).await;
    let queued = send(&account, "out1@pulse.example", 1_000);
    let mut job = store.enqueue(&queued).await.unwrap();
    assert!(matches!(
        store.remove_job(job.id).await,
        Err(CoreError::Validation(_))
    ));
    start(store, &mut job).await;
    job.record_outcome(SendOutcome::Accepted, queued.now, ProviderKind::Generic)
        .unwrap();
    store.save_job(&job, OutboxState::Sending).await.unwrap();

    assert_eq!(store.remove_job(job.id).await.unwrap(), queued.mime_blob);
    assert_eq!(store.job_for_message(job.message_id).await.unwrap(), None);
    let message = store.message(job.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Sent);
    assert!(matches!(
        store.remove_job(job.id).await,
        Err(CoreError::NotFound(_))
    ));
}

/// Deleting an account drops its jobs and returns their MIME blobs; other
/// accounts keep theirs.
pub async fn delete_account_returns_its_outbox_blobs(store: &dyn Store) {
    let doomed = setup(store).await;
    let kept = account_at("second@pulse.example");
    store.insert_account(&kept).await.unwrap();
    let gone = send(&doomed, "out1@pulse.example", 1_000);
    store.enqueue(&gone).await.unwrap();
    let stays = store
        .enqueue(&send(&kept, "out2@pulse.example", 1_000))
        .await
        .unwrap();

    assert_eq!(
        delete_whole(store, doomed.id, 2).await.unwrap(),
        vec![gone.mime_blob]
    );
    assert_eq!(
        store.jobs_in_state(OutboxState::Queued).await.unwrap(),
        vec![stays]
    );
}

/// `jobs_for_messages` finds the jobs of the messages that have one.
pub async fn jobs_are_found_for_many_messages(store: &dyn Store) {
    let account = setup(store).await;
    let first = store
        .enqueue(&send(&account, "j1@pulse.example", 1_000))
        .await
        .unwrap();
    let second = store
        .enqueue(&send(&account, "j2@pulse.example", 2_000))
        .await
        .unwrap();
    let received = store
        .ingest(&batch(
            &account,
            vec![incoming(
                "j3@pulse.example",
                "anna@pulse.example",
                &[OWNER],
                3_000,
            )],
            None,
        ))
        .await
        .unwrap()
        .inserted[0];

    let mut jobs = store
        .jobs_for_messages(&[first.message_id, received, second.message_id])
        .await
        .unwrap();

    jobs.sort_by_key(|job| job.created_at);
    assert_eq!(jobs, vec![first, second]);
}
