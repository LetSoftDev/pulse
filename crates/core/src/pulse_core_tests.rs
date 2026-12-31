//! Tests of [`PulseCore`](super::PulseCore), against the fakes.

use super::*;
use crate::events::CoreEvent;
use crate::model::{Category, OutboxState, ProviderKind, Settings};
use crate::ports::{AccountRepo, MessageRepo, OutboxRepo};
use crate::testing::fixtures::{OWNER, account, batch, incoming};
use crate::testing::{
    DirectSessions, FakeArchiveCodec, FakeAuthenticator, FakeMimeCodec, FakeServerFinder,
    FakeUnsubscriber, FixedClock, InMemoryBlobStore, InMemoryMailServer, InMemorySecretStore,
    InMemoryStore, RecordingNotifier, RecordingWorkers, WorkerCall, mail_reader, mail_writer,
    no_address_book, no_app_lock,
};
use crate::views::{ChatListQuery, UnfinishedSends};
use crate::{CoreError, Timestamp};

struct Fixture {
    store: Arc<InMemoryStore>,
    blobs: Arc<InMemoryBlobStore>,
    workers: Arc<RecordingWorkers>,
    core: PulseCore,
    account: crate::model::Account,
}

async fn fixture() -> Fixture {
    let store = Arc::new(InMemoryStore::new());
    let account = account();
    store.insert_account(&account).await.unwrap();
    let clock = Arc::new(FixedClock::new(Timestamp::from_millis(5_000)));
    let secrets = Arc::new(InMemorySecretStore::new());
    let (keys, reader) = mail_reader(store.clone(), secrets.clone(), clock.clone());
    let blobs = Arc::new(InMemoryBlobStore::new());
    let writer = mail_writer(store.clone(), blobs.clone(), secrets.clone(), clock.clone());
    let credentials = Arc::new(CredentialService::new(
        secrets,
        Arc::new(FakeAuthenticator::new()),
        clock.clone(),
    ));
    let transport = Arc::new(InMemoryMailServer::new());
    let workers = Arc::new(RecordingWorkers::new());
    let sessions = Arc::new(DirectSessions::new(
        store.clone(),
        transport.clone(),
        credentials.clone(),
    ));
    let core = PulseCore::new(CorePorts {
        store: store.clone(),
        blobs: blobs.clone(),
        search: store.clone(),
        transport,
        finder: Arc::new(FakeServerFinder::new()),
        unsubscriber: Arc::new(FakeUnsubscriber::new()),
        codec: Arc::new(FakeMimeCodec),
        archive: Arc::new(FakeArchiveCodec::new()),
        credentials,
        keys,
        reader,
        writer,
        workers: workers.clone(),
        sessions,
        clock,
        events: EventBus::default(),
        notifier: Arc::new(RecordingNotifier::new()),
        address_book: no_address_book(store.clone()),
        app_lock: no_app_lock(store.clone()),
    });
    Fixture {
        store,
        blobs,
        workers,
        core,
        account,
    }
}

fn request(conversation: ConversationId, text: &str) -> SendRequest {
    SendRequest {
        conversation,
        body_text: text.into(),
        bcc: Vec::new(),
        attachments: Vec::new(),
        reply_to: None,
        forward_of: None,
        encrypted: false,
        reveals_encrypted: false,
        draft_revision: None,
        send_at: None,
        from: None,
        to: None,
        unsigned: false,
    }
}

#[tokio::test]
async fn a_page_names_the_job_of_a_message_not_sent() {
    let f = fixture().await;
    let chat = f
        .core
        .start_chat(
            f.account.id,
            "anna@pulse.example".into(),
            Some("Anna".into()),
        )
        .await
        .unwrap();
    let job = f.core.send_message(request(chat, "Hi Anna")).await.unwrap();
    let page = f.core.conversation_page(chat, None, 50).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].outbox.as_ref().map(|j| j.id), Some(job));
    assert_eq!(
        page[0].outbox.as_ref().map(|j| j.state),
        Some(OutboxState::Queued)
    );

    f.core.cancel_outbox(job).await.unwrap();
    assert!(
        f.core
            .conversation_page(chat, None, 50)
            .await
            .unwrap()
            .is_empty()
    );
    let draft = f
        .core
        .draft(chat)
        .await
        .unwrap()
        .expect("text back in the draft");
    assert_eq!(draft.body_text, "Hi Anna");
}

#[tokio::test]
async fn received_mail_has_no_job() {
    let f = fixture().await;
    f.store
        .ingest(&batch(
            &f.account,
            vec![incoming(
                "m1@pulse.example",
                "anna@pulse.example",
                &[OWNER],
                1_000,
            )],
            None,
        ))
        .await
        .unwrap();
    let chats = f
        .core
        .chat_list(ChatListQuery::new(Category::Chat))
        .await
        .unwrap();
    let page = f
        .core
        .conversation_page(chats[0].conversation_id, None, 50)
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert!(page[0].outbox.is_none());
    assert_eq!(
        f.core.chat(chats[0].conversation_id).await.unwrap(),
        chats[0]
    );
}

#[tokio::test]
async fn stored_settings_are_announced() {
    let f = fixture().await;
    let mut events = f.core.subscribe();
    let bad = Settings {
        attachment_cache_bytes: 1,
        ..Settings::default()
    };
    assert!(f.core.update_settings(bad).await.is_err());
    assert_eq!(events.try_recv(), None);
    f.core.update_settings(Settings::default()).await.unwrap();
    assert_eq!(events.try_recv(), Some(CoreEvent::SettingsChanged));
}

#[tokio::test]
async fn settings_are_validated_before_they_are_saved() {
    let f = fixture().await;
    let mut settings = Settings {
        attachment_cache_bytes: Settings::MIN_ATTACHMENT_CACHE_BYTES - 1,
        ..Settings::default()
    };
    assert!(matches!(
        f.core.update_settings(settings).await,
        Err(CoreError::Validation(_))
    ));
    assert_eq!(f.core.settings().await.unwrap(), Settings::default());
    settings.attachment_cache_bytes = Settings::MIN_ATTACHMENT_CACHE_BYTES;
    settings.notifications.chats = false;
    f.core.update_settings(settings).await.unwrap();
    assert_eq!(f.core.settings().await.unwrap(), settings);
}

#[tokio::test]
async fn queries_and_local_commands_reach_the_store() {
    let f = fixture().await;
    f.store
        .ingest(&batch(
            &f.account,
            vec![incoming(
                "m1@pulse.example",
                "anna@pulse.example",
                &[OWNER],
                1_000,
            )],
            None,
        ))
        .await
        .unwrap();
    let main = ChatListQuery::new(Category::Chat);
    let chat = f.core.chat_list(main.clone()).await.unwrap()[0].conversation_id;
    assert_eq!(f.core.contacts("anna".into()).await.unwrap().len(), 1);
    let hits = f.core.search(SearchQuery::new("Body")).await.unwrap();
    assert_eq!(hits.len(), 1);

    f.core.mark_read(chat).await.unwrap();
    assert_eq!(
        f.core.chat_list(main.clone()).await.unwrap()[0].unread_count,
        0
    );
    f.core.archive(chat).await.unwrap();
    assert!(f.core.chat_list(main.clone()).await.unwrap().is_empty());
    let archived = ChatListQuery {
        archived: true,
        ..main.clone()
    };
    assert_eq!(f.core.chat_list(archived).await.unwrap().len(), 1);
    f.core.unarchive(chat).await.unwrap();
    f.core
        .classify(chat, Some(Category::Newsletter))
        .await
        .unwrap();
    assert!(f.core.chat_list(main).await.unwrap().is_empty());
}

#[tokio::test]
async fn subscribers_get_events_of_commands() {
    let f = fixture().await;
    let chat = f
        .core
        .start_chat(f.account.id, "anna@pulse.example".into(), None)
        .await
        .unwrap();
    let mut events = f.core.subscribe();
    f.core.archive(chat).await.unwrap();
    assert!(matches!(
        events.try_recv(),
        Some(CoreEvent::ConversationsChanged { .. })
    ));
}

#[tokio::test]
async fn unfinished_sends_counts_what_removing_the_account_loses() {
    let f = fixture().await;
    let chat = f
        .core
        .start_chat(f.account.id, "anna@pulse.example".into(), None)
        .await
        .unwrap();
    let job = f.core.send_message(request(chat, "Hi")).await.unwrap();
    let unfinished = async || f.core.unfinished_sends(f.account.id).await.unwrap();
    assert_eq!(unfinished().await, UnfinishedSends::default());
    let mut stored = f.store.outbox_job(job).await.unwrap();
    stored.start_sending().unwrap();
    f.store
        .save_job(&stored, OutboxState::Queued)
        .await
        .unwrap();
    stored
        .recover_interrupted(Timestamp::from_millis(6_000), ProviderKind::Generic)
        .unwrap();
    f.store
        .save_job(&stored, OutboxState::Sending)
        .await
        .unwrap();
    let mut later = request(chat, "Good morning");
    later.send_at = Some(Timestamp::from_millis(i64::MAX / 2));
    f.core.send_message(later).await.unwrap();
    let expected = UnfinishedSends {
        uncertain: 1,
        scheduled: 1,
    };
    assert_eq!(unfinished().await, expected);
}

/// Lowering the cache limit forgets the least recently used downloads at
/// once and deletes their files.
#[tokio::test]
async fn lowering_the_cache_limit_evicts_at_once() {
    let f = fixture().await;
    let mut blobs = Vec::new();
    for (at, id) in [(1, "old@pulse.example"), (2, "new@pulse.example")] {
        let mut message = incoming(id, "anna@pulse.example", &[OWNER], 1_000);
        message.attachments = vec![crate::model::AttachmentMeta {
            part_path: "2".into(),
            file_name: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 1,
        }];
        let stored = f
            .store
            .ingest(&batch(&f.account, vec![message], None))
            .await
            .unwrap();
        let attachment = f
            .store
            .message(stored.inserted[0])
            .await
            .unwrap()
            .attachments[0]
            .id;
        let blob = f.blobs.put(b"x").await.unwrap();
        let downloaded = crate::model::DownloadedBlob {
            blob,
            bytes: 60 * 1024 * 1024,
        };
        f.store
            .set_attachment_blob(attachment, Some(downloaded), Timestamp::from_millis(at))
            .await
            .unwrap();
        blobs.push(blob);
    }

    f.core
        .update_settings(Settings {
            attachment_cache_bytes: Settings::MIN_ATTACHMENT_CACHE_BYTES,
            ..Settings::default()
        })
        .await
        .unwrap();

    assert!(matches!(
        f.blobs.get(blobs[0]).await,
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(f.blobs.get(blobs[1]).await.unwrap(), b"x");
}

/// Marking read wakes the account's sync worker, which pushes `\Seen`;
/// nothing to mark wakes nothing.
#[tokio::test]
async fn mark_read_wakes_the_account() {
    let f = fixture().await;
    let message = incoming("r1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let chat = f
        .store
        .ingest(&batch(&f.account, vec![message], None))
        .await
        .unwrap()
        .conversations[0];

    f.core.mark_read(chat).await.unwrap();
    f.core.mark_read(chat).await.unwrap();

    let wakes: Vec<WorkerCall> = f
        .workers
        .calls()
        .into_iter()
        .filter(|call| matches!(call, WorkerCall::SyncNow(_)))
        .collect();
    assert_eq!(wakes, vec![WorkerCall::SyncNow(Some(f.account.id))]);
}

/// A star wakes the sync worker like a read mark, but only when it changes.
#[tokio::test]
async fn a_star_wakes_the_account_and_is_told() {
    let f = fixture().await;
    let message = incoming("r1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    let outcome = f
        .store
        .ingest(&batch(&f.account, vec![message], None))
        .await;
    let chat = outcome.unwrap().conversations[0];
    let page = f.core.conversation_page(chat, None, 9).await.unwrap();
    let id = page[0].message.id;
    let mut events = f.core.subscribe();

    f.core.set_starred(id, true).await.unwrap();
    f.core.set_starred(id, true).await.unwrap();

    let page = f.core.conversation_page(chat, None, 9).await.unwrap();
    assert!(page[0].message.starred);
    let calls = f.workers.calls().into_iter();
    let wakes = calls.filter(|call| matches!(call, WorkerCall::SyncNow(_)));
    assert_eq!(wakes.count(), 1);
    let account = f.account.id;
    for expected in [
        CoreEvent::ConversationsChanged { account },
        CoreEvent::MessagesChanged { conversation: chat },
    ] {
        assert_eq!(events.try_recv(), Some(expected));
    }
    assert_eq!(events.try_recv(), None);
    let gone = f.core.set_starred(crate::MessageId::new(), true).await;
    assert!(matches!(gone, Err(CoreError::NotFound(_))));
}

/// A page reads the jobs of its outgoing messages in one call.
#[tokio::test]
async fn a_page_reads_its_jobs_at_once() {
    let f = fixture().await;
    let chat = f
        .core
        .start_chat(f.account.id, "anna@pulse.example".into(), None)
        .await
        .unwrap();
    for text in ["one", "two", "three"] {
        f.core.send_message(request(chat, text)).await.unwrap();
    }

    let page = f.core.conversation_page(chat, None, 10).await.unwrap();

    assert_eq!(page.len(), 3);
    assert!(page.iter().all(|view| view.outbox.is_some()));
    assert_eq!(f.store.job_reads(), 0);
}

#[tokio::test]
async fn the_original_is_cleaned_by_the_codec() {
    let f = fixture().await;
    let mut message = incoming("h1@pulse.example", "anna@pulse.example", &[OWNER], 1_000);
    message.body_html = Some("<p>Hi</p>".into());
    let stored = f
        .store
        .ingest(&batch(&f.account, vec![message], None))
        .await
        .unwrap();

    let view = f
        .core
        .original_message(
            stored.inserted[0],
            RemoteImages::Blocked,
            crate::model::EmbeddedImages::default(),
        )
        .await
        .unwrap();

    assert_eq!(
        view,
        OriginalView::Html(crate::model::CleanHtml::new(
            "&lt;p&gt;Hi&lt;/p&gt;".into(),
            0
        ))
    );
}
