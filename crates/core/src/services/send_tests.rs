//! Tests of [`SendService`](super::SendService).

use super::*;
use crate::model::DraftAttachment;
use crate::model::{
    MessageContent, MessageStatus, OutboxState, ProviderKind, SendOutcome, Settings,
};
use crate::ports::{
    AccountRepo, ConversationRepo, DraftRepo, MessageRepo, OutboxRepo, SettingsRepo,
};
use crate::services::SendRequest;
use crate::testing::fixtures::{account, mailbox};
use crate::testing::{
    FakeMimeCodec, FixedClock, InMemoryBlobStore, InMemoryStore, RecordingWorkers, WorkerCall,
};
use crate::{AccountId, Timestamp};

struct Fixture {
    store: Arc<InMemoryStore>,
    blobs: Arc<InMemoryBlobStore>,
    workers: Arc<RecordingWorkers>,
    service: SendService,
    account: AccountId,
    chat: ConversationId,
}

async fn fixture() -> Fixture {
    let store = Arc::new(InMemoryStore::new());
    let blobs = Arc::new(InMemoryBlobStore::new());
    let workers = Arc::new(RecordingWorkers::new());
    let account = account();
    store.insert_account(&account).await.unwrap();
    let chat = store
        .open_direct(
            account.id,
            &mailbox("anna@pulse.example", Some("Anna")),
            Timestamp::from_millis(1),
        )
        .await
        .unwrap();
    let service = SendService::new(
        store.clone(),
        blobs.clone(),
        Arc::new(FakeMimeCodec),
        workers.clone(),
        Arc::new(FixedClock::new(Timestamp::from_millis(5_000))),
        EventBus::default(),
    );
    Fixture {
        store,
        blobs,
        workers,
        service,
        account: account.id,
        chat: chat.id,
    }
}

fn request(chat: ConversationId, text: &str) -> SendRequest {
    SendRequest {
        conversation: chat,
        body_text: text.into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
    }
}

async fn attachment(blobs: &InMemoryBlobStore, content: &[u8]) -> DraftAttachment {
    DraftAttachment {
        file_name: "plan.pdf".into(),
        mime_type: "application/pdf".into(),
        size: content.len() as u64,
        blob: blobs.put(content).await.unwrap(),
    }
}

#[tokio::test]
async fn send_queues_files_and_wakes_the_worker() {
    let f = fixture().await;
    let file = attachment(&f.blobs, b"pdf").await;
    f.store
        .save_draft(&Draft {
            conversation_id: f.chat,
            account_id: f.account,
            body_text: "Hello Anna".into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: vec![file.clone()],
            updated_at: Timestamp::from_millis(4_000),
        })
        .await
        .unwrap();
    let mut sent = request(f.chat, "Hello Anna");
    sent.attachments = vec![file.clone()];
    sent.draft_revision = Some(Timestamp::from_millis(4_000));
    let id = f.service.send(sent).await.unwrap();

    let job = f.store.outbox_job(id).await.unwrap();
    assert_eq!(job.state, OutboxState::Queued);
    let message = f.store.message(job.message_id).await.unwrap();
    assert_eq!(message.status, MessageStatus::Sending);
    assert_eq!(message.body_text, "Hello Anna");
    assert_eq!(message.to[0].address.as_str(), "anna@pulse.example");
    assert_eq!(message.attachments.len(), 1);
    assert_eq!(f.store.draft(f.chat).await.unwrap(), None);
    assert!(matches!(
        f.blobs.get(file.blob).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(f.blobs.get(job.mime_blob).await.is_ok());
    assert_eq!(f.workers.calls(), vec![WorkerCall::WakeOutbox]);
}

#[tokio::test]
async fn a_message_can_be_taken_back_before_it_is_due() {
    let f = fixture().await;
    let now = Timestamp::from_millis(5_000);
    let due_of = async |text: &str| {
        let id = f.service.send(request(f.chat, text)).await.unwrap();
        let job = f.store.outbox_job(id).await.unwrap();
        (job.next_attempt_at, job.is_held(now))
    };
    let later = now.plus(SendService::UNDO_WINDOW);
    assert_eq!(due_of("Oops").await, (Some(later), true));

    let settings = Settings {
        undo_send: false,
        ..Settings::default()
    };
    f.store.save_settings(&settings).await.unwrap();
    assert_eq!(due_of("At once").await, (Some(now), false));
}

/// A clock that moves on by a second whenever it is read, like the time a
/// message with large files takes to build.
struct SlowWork(std::sync::atomic::AtomicI64);

impl Clock for SlowWork {
    fn now(&self) -> Timestamp {
        let read = self.0.fetch_add(1_000, std::sync::atomic::Ordering::SeqCst);
        Timestamp::from_millis(read)
    }
}

#[tokio::test]
async fn the_undo_window_opens_when_the_message_is_queued() {
    let f = fixture().await;
    let service = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        Arc::new(FakeMimeCodec),
        f.workers.clone(),
        Arc::new(SlowWork(5_000.into())),
        EventBus::default(),
    );
    let id = service.send(request(f.chat, "Large")).await.unwrap();
    let job = f.store.outbox_job(id).await.unwrap();
    let too_early = job.created_at.plus(SendService::UNDO_WINDOW);
    assert!(job.next_attempt_at > Some(too_early), "building took time");
}

#[tokio::test]
async fn nothing_to_send_is_refused_and_stores_nothing() {
    let f = fixture().await;
    let result = f.service.send(request(f.chat, "  ")).await;
    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert_eq!(f.blobs.usage_bytes().await.unwrap(), 0);
    assert!(f.workers.calls().is_empty());
}

/// A caller that forgets the original's files must not lose them silently.
#[tokio::test]
async fn a_forward_without_the_originals_files_is_refused() {
    let f = fixture().await;
    let file = attachment(&f.blobs, b"pdf").await;
    let mut with_file = request(f.chat, "the plan");
    with_file.attachments = vec![file];
    f.service.send(with_file).await.unwrap();
    let page = f.store.messages_page(f.chat, None, 1).await.unwrap();
    let mut forward = request(f.chat, "see below");
    forward.forward_of = Some(page[0].id);

    let result = f.service.send(forward).await;

    assert!(
        matches!(result, Err(CoreError::Validation(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn cancel_brings_the_text_and_files_back_as_the_draft() {
    let f = fixture().await;
    let mut sent = request(f.chat, "Second thoughts");
    sent.attachments = vec![attachment(&f.blobs, b"pdf").await];
    let id = f.service.send(sent).await.unwrap();
    let job = f.store.outbox_job(id).await.unwrap();

    f.service.cancel(id).await.unwrap();
    let draft = f.store.draft(f.chat).await.unwrap().unwrap();
    assert_eq!(draft.body_text, "Second thoughts");
    assert_eq!(
        f.blobs.get(draft.attachments[0].blob).await.unwrap(),
        b"pdf"
    );
    assert!(matches!(
        f.store.outbox_job(id).await,
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        f.blobs.get(job.mime_blob).await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn an_uncertain_job_cannot_be_cancelled_but_can_be_sent_again() {
    let f = fixture().await;
    let id = f.service.send(request(f.chat, "Hi")).await.unwrap();
    let mut job = f.store.outbox_job(id).await.unwrap();
    job.start_sending().unwrap();
    f.store.save_job(&job, OutboxState::Queued).await.unwrap();
    job.record_outcome(
        SendOutcome::Unknown("eof".into()),
        Timestamp::from_millis(6_000),
        ProviderKind::Generic,
    )
    .unwrap();
    f.store.save_job(&job, OutboxState::Sending).await.unwrap();

    assert!(matches!(
        f.service.cancel(id).await,
        Err(CoreError::Validation(_))
    ));
    f.service.retry(id).await.unwrap();
    assert_eq!(
        f.store.outbox_job(id).await.unwrap().state,
        OutboxState::Queued
    );
    assert_eq!(
        f.workers.calls(),
        vec![WorkerCall::WakeOutbox, WorkerCall::WakeOutbox]
    );
}

/// "It arrived": the uncertain message counts as sent, and nothing goes out.
#[tokio::test]
async fn an_uncertain_message_can_be_confirmed() {
    let f = fixture().await;
    let id = f.service.send(request(f.chat, "Hi")).await.unwrap();
    assert!(matches!(
        f.service.confirm(id).await,
        Err(CoreError::Validation(_))
    ));
    let mut job = f.store.outbox_job(id).await.unwrap();
    job.start_sending().unwrap();
    f.store.save_job(&job, OutboxState::Queued).await.unwrap();
    let now = Timestamp::from_millis(6_000);
    let unknown = SendOutcome::Unknown("eof".into());
    job.record_outcome(unknown, now, ProviderKind::Generic)
        .unwrap();
    f.store.save_job(&job, OutboxState::Sending).await.unwrap();

    f.service.confirm(id).await.unwrap();
    let job = f.store.outbox_job(id).await.unwrap();
    assert_eq!(job.state, OutboxState::Accepted);
    assert_eq!(job.last_error, None);
}

/// A message being sent is taken back only after its attempt has ended:
/// here the workers cannot stop it, so nothing changes.
#[tokio::test]
async fn cancel_asks_to_stop_a_send_in_progress_first() {
    let f = fixture().await;
    let id = f.service.send(request(f.chat, "Hi")).await.unwrap();
    let mut job = f.store.outbox_job(id).await.unwrap();
    job.start_sending().unwrap();
    f.store.save_job(&job, OutboxState::Queued).await.unwrap();

    assert!(matches!(
        f.service.cancel(id).await,
        Err(CoreError::Validation(_))
    ));
    assert_eq!(
        f.workers.calls(),
        vec![WorkerCall::WakeOutbox, WorkerCall::StopSend(id)]
    );
    assert_eq!(f.store.outbox_job(id).await.unwrap(), job);
}

/// The worker takes the job up while its files are read: the attempt is
/// stopped then, instead of being let go.
#[tokio::test]
async fn cancel_stops_a_send_that_begins_meanwhile() {
    let f = fixture().await;
    let id = f.service.send(request(f.chat, "Hi")).await.unwrap();
    let mut job = f.store.outbox_job(id).await.unwrap();
    let gate = f.blobs.pause_gets();
    let begins = async {
        gate.parked().await;
        job.start_sending().unwrap();
        f.store.save_job(&job, OutboxState::Queued).await.unwrap();
        gate.release();
    };

    let (cancelled, ()) = tokio::join!(f.service.cancel(id), begins);

    // These workers cannot stop it, but they were asked to.
    assert!(matches!(cancelled, Err(CoreError::Validation(_))));
    assert_eq!(f.workers.calls().last(), Some(&WorkerCall::StopSend(id)));
}

#[tokio::test]
async fn bcc_is_kept_locally_and_left_out_of_the_mime() {
    let f = fixture().await;
    let mut sent = request(f.chat, "Hi");
    sent.bcc = vec![mailbox("dana@pulse.example", None)];
    let id = f.service.send(sent).await.unwrap();
    let job = f.store.outbox_job(id).await.unwrap();
    let message = f.store.message(job.message_id).await.unwrap();
    assert_eq!(message.bcc, vec![mailbox("dana@pulse.example", None)]);
    let mime = f.blobs.get(job.mime_blob).await.unwrap();
    assert!(!String::from_utf8_lossy(&mime).contains("dana"));
}

/// The user saves a newer draft while the message is being built.
struct TypesDuringBuild {
    store: Arc<InMemoryStore>,
    newer: Draft,
}

#[async_trait::async_trait]
impl MimeCodec for TypesDuringBuild {
    async fn parse(
        &self,
        raw: Vec<u8>,
        fallback_date: Timestamp,
    ) -> CoreResult<crate::model::IncomingMessage> {
        FakeMimeCodec.parse(raw, fallback_date).await
    }
    async fn parse_partial(
        &self,
        partial: crate::model::PartialMessage,
    ) -> CoreResult<crate::model::IncomingMessage> {
        FakeMimeCodec.parse_partial(partial).await
    }
    async fn attachment_content(&self, raw: Vec<u8>, part_path: String) -> CoreResult<Vec<u8>> {
        FakeMimeCodec.attachment_content(raw, part_path).await
    }
    async fn decode_part(&self, body: Vec<u8>, encoding: String) -> CoreResult<Vec<u8>> {
        FakeMimeCodec.decode_part(body, encoding).await
    }
    async fn encrypted_content(&self, raw: Vec<u8>) -> CoreResult<Option<Vec<u8>>> {
        FakeMimeCodec.encrypted_content(raw).await
    }
    async fn parse_content(&self, content: Vec<u8>) -> CoreResult<MessageContent> {
        FakeMimeCodec.parse_content(content).await
    }
    async fn build(&self, message: crate::model::OutgoingMessage) -> CoreResult<Vec<u8>> {
        self.store.save_draft(&self.newer).await?;
        FakeMimeCodec.build(message).await
    }
    async fn clean_html(
        &self,
        html: String,
        remote: crate::model::RemoteImages,
        embedded: crate::model::EmbeddedImages,
    ) -> CoreResult<crate::model::CleanHtml> {
        FakeMimeCodec.clean_html(html, remote, embedded).await
    }
    async fn embedded_images(&self, raw: Vec<u8>) -> CoreResult<crate::model::EmbeddedImages> {
        FakeMimeCodec.embedded_images(raw).await
    }
    async fn unsubscribe_headers(
        &self,
        raw: Vec<u8>,
    ) -> CoreResult<Option<crate::model::UnsubscribeHeaders>> {
        FakeMimeCodec.unsubscribe_headers(raw).await
    }
    async fn photo_preview(
        &self,
        content: Vec<u8>,
    ) -> CoreResult<Option<crate::model::PhotoPreview>> {
        FakeMimeCodec.photo_preview(content).await
    }
}

#[tokio::test]
async fn a_draft_saved_meanwhile_is_kept_with_its_files() {
    let f = fixture().await;
    let shared = attachment(&f.blobs, b"shared").await;
    let sent_only = attachment(&f.blobs, b"sent").await;
    let first = Draft {
        conversation_id: f.chat,
        account_id: f.account,
        body_text: "Hello".into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: vec![shared.clone(), sent_only.clone()],
        updated_at: Timestamp::from_millis(4_000),
    };
    f.store.save_draft(&first).await.unwrap();
    let newer = Draft {
        body_text: "typed after pressing Send".into(),
        attachments: vec![shared.clone()],
        updated_at: Timestamp::from_millis(4_500),
        ..first.clone()
    };
    let service = SendService::new(
        f.store.clone(),
        f.blobs.clone(),
        Arc::new(TypesDuringBuild {
            store: f.store.clone(),
            newer: newer.clone(),
        }),
        f.workers.clone(),
        Arc::new(FixedClock::new(Timestamp::from_millis(5_000))),
        EventBus::default(),
    );
    let mut sent = request(f.chat, "Hello");
    sent.attachments = first.attachments.clone();
    sent.draft_revision = Some(first.updated_at);
    service.send(sent).await.unwrap();

    assert_eq!(f.store.draft(f.chat).await.unwrap(), Some(newer));
    assert!(f.blobs.get(shared.blob).await.is_ok());
    assert!(matches!(
        f.blobs.get(sent_only.blob).await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn cancel_adds_the_text_after_a_draft_already_there() {
    let f = fixture().await;
    let mut sent = request(f.chat, "Sent text");
    sent.bcc = vec![mailbox("dana@pulse.example", None)];
    let id = f.service.send(sent).await.unwrap();
    f.store
        .save_draft(&Draft {
            conversation_id: f.chat,
            account_id: f.account,
            body_text: "Typing".into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            updated_at: Timestamp::from_millis(5_500),
        })
        .await
        .unwrap();
    f.service.cancel(id).await.unwrap();
    let draft = f.store.draft(f.chat).await.unwrap().unwrap();
    assert_eq!(draft.body_text, "Typing\n\nSent text");
    assert_eq!(draft.bcc, vec![mailbox("dana@pulse.example", None)]);
}

/// An autosave that lands after the composer read the draft (and before
/// the send reaches the store) is kept: only the draft the user saw is
/// cleared (review M-4).
#[tokio::test]
async fn a_draft_saved_after_the_composer_read_it_is_kept() {
    let f = fixture().await;
    let draft = |text: &str, at: i64| Draft {
        conversation_id: f.chat,
        account_id: f.account,
        body_text: text.into(),
        reply_to: None,
        bcc: Vec::new(),
        attachments: Vec::new(),
        updated_at: Timestamp::from_millis(at),
    };
    f.store.save_draft(&draft("Hello", 4_000)).await.unwrap();
    let mut sent = request(f.chat, "Hello");
    sent.draft_revision = Some(Timestamp::from_millis(4_000));
    let newer = draft("Hello, and one more thing", 4_500);
    f.store.save_draft(&newer).await.unwrap();
    f.service.send(sent).await.unwrap();
    assert_eq!(f.store.draft(f.chat).await.unwrap(), Some(newer));
}

/// *Send later*: the recipient sees the chosen time as the date, the chat
/// the time it was written until then.
#[tokio::test]
async fn a_message_for_later_is_due_and_dated_at_its_time() {
    let f = fixture().await;
    let (now, later) = (5_000, Timestamp::from_millis(3_600_000));
    let mut sent = request(f.chat, "Good morning");
    sent.send_at = Some(later);
    let id = f.service.send(sent).await.unwrap();
    let job = f.store.outbox_job(id).await.unwrap();
    assert_eq!(
        (job.next_attempt_at, job.send_at),
        (Some(later), Some(later))
    );
    let mime = f.blobs.get(job.mime_blob).await.unwrap();
    let built = FakeMimeCodec.parse(mime, Timestamp::from_millis(0)).await;
    assert_eq!(built.unwrap().date, later);
    let message = f.store.message(job.message_id).await.unwrap();
    assert_eq!(message.date, Timestamp::from_millis(now));
}

#[tokio::test]
async fn a_time_that_has_passed_sends_nothing() {
    let f = fixture().await;
    for passed in [4_999, 5_000] {
        let mut sent = request(f.chat, "Good morning");
        sent.send_at = Some(Timestamp::from_millis(passed));
        let refused = f.service.send(sent).await;
        assert!(matches!(refused, Err(CoreError::Validation(_))));
    }
    assert!(f.store.all_messages().is_empty());
    assert_eq!(f.workers.calls(), []);
}
