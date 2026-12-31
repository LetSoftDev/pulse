//! A sync engine wired to the in-memory fakes of `pulse-core`, on tokio's
//! paused clock: every delay (backoff, IDLE timeout, retry schedule) runs
//! instantly and deterministically, with no real sleeps.

#![allow(dead_code, reason = "each test file uses part of the harness")]

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pulse_core::events::EventBus;
use pulse_core::model::{Account, Message, ProviderKind, Settings};
use pulse_core::ports::{AccountRepo, Clock, ConversationRepo, SettingsRepo, Store, WorkerControl};
use pulse_core::services::{CredentialService, KeyService, SendRequest, SendService};
use pulse_core::testing::fixtures::{OWNER, account, mailbox};
use pulse_core::testing::{
    FakeAuthenticator, FakeMimeCodec, InMemoryBlobStore, InMemoryMailServer, InMemorySecretStore,
    InMemoryStore, RecordingNotifier, mail_reader, mail_writer, no_address_book, no_app_lock,
};
use pulse_core::{ConversationId, Secret, Timestamp};
use pulse_sync::{Supervisor, SyncContext, SyncSettings};
use tokio::time::Instant;

/// "Now" on tokio's clock, from a fixed start: paused time moves it.
pub struct TokioClock {
    origin: Instant,
    start: Timestamp,
    /// Time slept: it moves the clock, but no timer.
    slept: Mutex<Duration>,
}

impl TokioClock {
    pub fn now_for_tests(&self) -> Timestamp {
        self.now()
    }
}

impl Clock for TokioClock {
    fn now(&self) -> Timestamp {
        let slept = *self.slept.lock().unwrap();
        self.start.plus(self.origin.elapsed() + slept)
    }
}

/// The epoch of the tests: 2026-12-01.
pub const START: Timestamp = Timestamp::from_millis(1_796_083_200_000);
pub const PEER: &str = "anna@pulse.example";
pub const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Harness {
    pub server: InMemoryMailServer,
    pub store: Arc<InMemoryStore>,
    pub blobs: Arc<InMemoryBlobStore>,
    pub clock: Arc<TokioClock>,
    pub events: EventBus,
    pub secrets: Arc<InMemorySecretStore>,
    pub keys: Arc<KeyService>,
    pub notices: Arc<RecordingNotifier>,
    pub ctx: Arc<SyncContext>,
    pub account: Account,
}

/// Small batches and limits, so a few messages exercise every path.
pub fn settings() -> SyncSettings {
    SyncSettings {
        batch_size: 3,
        full_fetch_limit: 600,
        // About two fake messages: most batches end early.
        batch_bytes: 320,
        text_part_limit: 200,
        idle_wait: Duration::from_secs(60),
        flag_window: 100,
        flag_refresh: Duration::from_secs(60),
        retry_first: Duration::from_secs(5),
        retry_max: Duration::from_secs(600),
        outbox_batch: 10,
        stop_grace: Duration::from_secs(5),
        on_demand_linger: Duration::from_secs(30),
        on_demand_timeout: Duration::from_secs(60),
        reminder_check: Duration::from_secs(30),
    }
}

impl Harness {
    pub async fn new(provider: ProviderKind) -> Self {
        Self::with_settings(provider, settings()).await
    }

    pub async fn with_settings(provider: ProviderKind, settings: SyncSettings) -> Self {
        let server = InMemoryMailServer::new();
        server.add_user(OWNER, &Secret::from("owner-pw".to_owned()));
        server.add_user(PEER, &Secret::from("anna-pw".to_owned()));
        let store = Arc::new(InMemoryStore::new());
        let blobs = Arc::new(InMemoryBlobStore::new());
        let clock = Arc::new(TokioClock {
            origin: Instant::now(),
            start: START,
            slept: Mutex::default(),
        });
        let mut account = account();
        account.provider = provider;
        account.history_days = Some(30);
        store.insert_account(&account).await.unwrap();
        // What is queued is due at once, unless a test is about the wait.
        let at_once = Settings {
            undo_send: false,
            ..Settings::default()
        };
        store.save_settings(&at_once).await.unwrap();
        let secrets = Arc::new(InMemorySecretStore::new());
        let credentials = Arc::new(CredentialService::new(
            secrets.clone(),
            Arc::new(FakeAuthenticator::new()),
            clock.clone(),
        ));
        credentials
            .save_password(&account, &Secret::from("owner-pw".to_owned()))
            .await
            .unwrap();
        let (keys, reader) = mail_reader(store.clone(), secrets.clone(), clock.clone());
        let events = EventBus::default();
        let notices = Arc::new(RecordingNotifier::new());
        let ctx = Arc::new(SyncContext {
            store: store.clone(),
            blobs: blobs.clone(),
            transport: Arc::new(server.clone()),
            reader,
            writer: mail_writer(store.clone(), blobs.clone(), secrets.clone(), clock.clone()),
            credentials,
            clock: clock.clone(),
            events: events.clone(),
            notifier: notices.clone(),
            address_book: no_address_book(store.clone()),
            app_lock: no_app_lock(store.clone()),
            settings,
        });
        Self {
            server,
            store,
            blobs,
            clock,
            events,
            secrets,
            keys,
            notices,
            ctx,
            account,
        }
    }

    /// Delivers a fake-format message from Anna, received `age` ago.
    pub fn deliver(&self, folder: &str, id: &str, age: Duration) -> u32 {
        let raw = FakeMimeCodec::mail(id, PEER, &[OWNER], START.as_millis());
        self.deliver_raw(folder, raw, age)
    }

    pub fn deliver_raw(&self, folder: &str, raw: Vec<u8>, age: Duration) -> u32 {
        let millis = i64::try_from(age.as_millis()).unwrap();
        let received = Timestamp::from_millis(self.clock.now().as_millis() - millis);
        self.server
            .deliver(OWNER, folder, &raw, Some(received))
            .unwrap()
    }

    pub async fn start(&self) -> Arc<Supervisor> {
        let supervisor = Supervisor::start(self.ctx.clone());
        supervisor.start_account(self.account.id).await.unwrap();
        supervisor
    }

    pub fn send_service(&self, workers: Arc<dyn WorkerControl>) -> SendService {
        SendService::new(
            self.store.clone(),
            self.blobs.clone(),
            mail_writer(
                self.store.clone(),
                self.blobs.clone(),
                self.secrets.clone(),
                self.clock.clone(),
            ),
            workers,
            self.clock.clone(),
            self.events.clone(),
        )
    }

    /// The direct conversation with Anna.
    pub async fn chat(&self) -> ConversationId {
        self.store
            .open_direct(self.account.id, &mailbox(PEER, None), START)
            .await
            .unwrap()
            .id
    }

    pub fn request(chat: ConversationId, text: &str) -> SendRequest {
        SendRequest {
            conversation: chat,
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

    /// Every stored message of the account's conversations, oldest first.
    pub fn messages(&self) -> Vec<Message> {
        self.store.all_messages()
    }

    pub fn clock_now_millis(&self) -> i64 {
        self.clock.now().as_millis()
    }

    /// The computer sleeps for `time`: timers stand still, the clock goes on.
    pub fn sleep_computer(&self, time: Duration) {
        *self.clock.slept.lock().unwrap() += time;
    }

    pub fn clock_elapsed(&self) -> Duration {
        self.clock.origin.elapsed()
    }

    pub fn ids(&self) -> Vec<String> {
        self.messages()
            .into_iter()
            .map(|m| m.message_id_header)
            .collect()
    }
}

/// Polls `check` on tokio's (paused) clock until it holds; panics after
/// an hour of simulated time.
pub async fn eventually<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    // Paused time only moves when every task waits. A worker that spins
    // (a zero delay in a loop) stops it, so also watch the wall clock.
    let started = std::time::Instant::now();
    for _ in 0..3_600 {
        if check().await {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "simulated time stopped (a worker spins?) waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("never happened: {what}");
}

/// Lets the workers run for `duration` of simulated time.
pub async fn run_for(duration: Duration) {
    tokio::time::sleep(duration).await;
}

pub fn store_of(harness: &Harness) -> &dyn Store {
    harness.store.as_ref()
}
