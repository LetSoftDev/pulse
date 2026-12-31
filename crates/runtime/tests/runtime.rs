//! Starting and stopping Pulse over the core's fakes. Plain tests:
//! `start` and `shutdown` block, as they do on the app's main thread.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pulse_core::facade::{NewAccount, Pulse, SignIn};
use pulse_core::model::{
    AccountActivity, AutoLock, Category, Endpoint, Notice, ProviderKind, Security,
};
use pulse_core::services::SendRequest;
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemoryMailServer, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::views::{ChatListItem, ChatListQuery};
use pulse_core::{AccountId, ConversationId, OutboxJobId, Secret, Timestamp};
use pulse_runtime::{Adapters, PulseRuntime, StartError};

const ANNA: &str = "anna@pulse.example";

/// One user's world: the fakes survive restarts, like the keychain and
/// the mail server do.
struct World {
    secrets: Arc<InMemorySecretStore>,
    server: Arc<InMemoryMailServer>,
    notices: Arc<RecordingNotifier>,
}

impl World {
    fn new() -> Self {
        let server = InMemoryMailServer::new();
        server.add_user(ANNA, &Secret::from("anna-pw".to_owned()));
        Self {
            secrets: Arc::new(InMemorySecretStore::new()),
            server: Arc::new(server),
            notices: Arc::new(RecordingNotifier::new()),
        }
    }

    fn adapters(&self) -> Adapters {
        Adapters {
            secrets: self.secrets.clone(),
            transport: self.server.clone(),
            finder: Arc::new(FakeServerFinder::new()),
            unsubscriber: Arc::new(FakeUnsubscriber::new()),
            authenticator: Arc::new(FakeAuthenticator::new()),
            notifier: self.notices.clone(),
            address_book: Arc::new(FakeAddressBook::new()),
            owner_check: Arc::new(FakeOwnerCheck::new()),
        }
    }

    fn start(&self, dir: &Path) -> PulseRuntime {
        PulseRuntime::start(dir, self.adapters()).unwrap()
    }
}

fn endpoint(host: &str) -> Option<Endpoint> {
    Some(Endpoint {
        host: host.into(),
        port: 993,
        security: Security::Tls,
    })
}

fn add_anna(runtime: &PulseRuntime) -> AccountId {
    let account = NewAccount {
        address: ANNA.into(),
        display_name: Some("Anna".into()),
        provider: ProviderKind::Generic,
        imap: endpoint("imap.pulse.example"),
        smtp: endpoint("smtp.pulse.example"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from("anna-pw".to_owned())),
    };
    runtime
        .handle()
        .block_on(runtime.pulse().add_account(account))
        .unwrap()
}

/// Polls `check` for up to ten seconds of real time.
fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn activity(runtime: &PulseRuntime, account: AccountId) -> AccountActivity {
    let views = runtime
        .handle()
        .block_on(runtime.pulse().accounts())
        .unwrap();
    views
        .into_iter()
        .find(|view| view.account.id == account)
        .map_or(AccountActivity::Stopped, |view| view.activity)
}

fn chats(runtime: &PulseRuntime) -> Vec<ChatListItem> {
    let pulse = runtime.pulse();
    let mut all = Vec::new();
    for category in [Category::Chat, Category::OtherMail, Category::Newsletter] {
        let rows = runtime
            .handle()
            .block_on(pulse.chat_list(ChatListQuery::new(category)))
            .unwrap();
        all.extend(rows);
    }
    all
}

fn deliver_from_ben(world: &World) {
    let raw = "From: Ben <ben@pulse.example>\r\n\
               To: anna@pulse.example\r\n\
               Subject: Lunch\r\n\
               Message-ID: <lunch-1@pulse.example>\r\n\
               Date: Fri, 18 Dec 2026 10:00:00 +0000\r\n\
               Content-Type: text/plain; charset=utf-8\r\n\
               \r\n\
               Lunch at noon?\r\n";
    let now = Timestamp::from_millis(1_797_588_000_000);
    world
        .server
        .deliver(ANNA, "INBOX", raw.as_bytes(), Some(now))
        .unwrap();
}

#[test]
fn a_new_account_syncs_and_notifies() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let anna = add_anna(&runtime);
    wait_for("idle", || activity(&runtime, anna) == AccountActivity::Idle);

    deliver_from_ben(&world);
    wait_for("the chat shows", || !chats(&runtime).is_empty());
    wait_for("a notice", || !world.notices.notices().is_empty());
    let notices = world.notices.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        matches!(&notices[0], Notice::NewMessage { sender: Some(name), .. } if name == "Ben"),
        "{notices:?}"
    );
    runtime.shutdown();
}

#[test]
fn a_restart_keeps_the_data_and_starts_the_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let anna = add_anna(&runtime);
    wait_for("idle", || activity(&runtime, anna) == AccountActivity::Idle);
    deliver_from_ben(&world);
    wait_for("the chat shows", || !chats(&runtime).is_empty());
    runtime.shutdown();

    let again = world.start(dir.path());
    wait_for("idle again", || {
        activity(&again, anna) == AccountActivity::Idle
    });
    assert_eq!(chats(&again).len(), 1);
    again.shutdown();
}

#[test]
fn a_lock_is_closed_at_the_next_start_and_keeps_the_notices_silent() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let anna = add_anna(&runtime);
    assert!(!runtime.pulse().app_lock().locked);
    let hour = AutoLock::Hour;
    let pulse = runtime.pulse();
    runtime
        .handle()
        .block_on(pulse.set_auto_lock(hour, "test".into()))
        .unwrap();
    drop(pulse);
    assert_eq!(world.notices.withdrawals(), 0);
    runtime.shutdown();
    assert_eq!(world.notices.withdrawals(), 1, "nothing is left behind");

    let again = world.start(dir.path());
    let lock = again.pulse().app_lock();
    assert!(lock.locked && lock.auto == hour);
    assert_eq!(world.notices.withdrawals(), 2, "nor after a crash");
    wait_for("idle", || activity(&again, anna) == AccountActivity::Idle);
    deliver_from_ben(&world);
    wait_for("the chat shows", || !chats(&again).is_empty());
    wait_for("a notice", || !world.notices.notices().is_empty());
    assert_eq!(world.notices.notices(), [Notice::NewMessages { count: 1 }]);
    again.shutdown();
}

#[test]
fn a_second_runtime_on_the_same_dir_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let second = PulseRuntime::start(dir.path(), world.adapters());
    assert!(matches!(second, Err(StartError::AlreadyRunning)));
    runtime.shutdown();
    world.start(dir.path()).shutdown();
}

#[test]
fn a_kept_handle_holds_the_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let kept: Arc<dyn Pulse> = runtime.pulse();
    runtime.shutdown();
    assert!(matches!(
        PulseRuntime::start(dir.path(), world.adapters()),
        Err(StartError::AlreadyRunning)
    ));
    drop(kept);
    world.start(dir.path()).shutdown();
}

#[test]
fn a_runtime_dropped_without_shutdown_releases_the_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    drop(world.start(dir.path()));
    world.start(dir.path()).shutdown();
}

/// What Anna types to Ben: a mail reader takes the last line for a quote.
const TYPED: &str = "I will be there.\n\nThe plan was:\n> Lunch at noon";

/// Sends [`TYPED`] with *undo send* on, as it is by default.
fn send_to_ben(runtime: &PulseRuntime, account: AccountId) -> (ConversationId, OutboxJobId) {
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let to = "ben@pulse.example".to_owned();
        let chat = pulse.start_chat(account, to, None).await.unwrap();
        let request = SendRequest {
            conversation: chat,
            body_text: TYPED.into(),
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
        };
        (chat, pulse.send_message(request).await.unwrap())
    })
}

#[test]
fn a_message_taken_back_reads_as_it_was_typed() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let anna = add_anna(&runtime);
    let (chat, job) = send_to_ben(&runtime, anna);
    let pulse = runtime.pulse();
    let draft = runtime.handle().block_on(async {
        pulse.cancel_outbox(job).await.unwrap();
        pulse.draft(chat).await.unwrap().unwrap()
    });
    assert_eq!(draft.body_text, TYPED);
    assert!(world.server.sent().is_empty());
    drop(pulse);
    runtime.shutdown();
}

#[test]
fn closing_sends_a_message_that_could_still_be_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new();
    let runtime = world.start(dir.path());
    let anna = add_anna(&runtime);
    wait_for("idle", || activity(&runtime, anna) == AccountActivity::Idle);
    send_to_ben(&runtime, anna);
    assert!(
        world.server.sent().is_empty(),
        "it waits for a change of mind"
    );
    runtime.shutdown();
    assert_eq!(world.server.sent().len(), 1);
}
