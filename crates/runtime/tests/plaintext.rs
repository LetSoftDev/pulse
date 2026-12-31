//! Done criterion 4 (spec §11): what the user reads, writes and signs in
//! with is nowhere in the clear in Pulse's files, whether Pulse is running
//! (the write-ahead log exists then) or closed: not in the database, not
//! in the files, not in the logs. One test function: the log subscriber is
//! process-wide.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pulse_core::facade::{NewAccount, Pulse, SignIn};
use pulse_core::model::{
    AccountActivity, Draft, Endpoint, MessageStatus, ProviderKind, Security, SendOutcome,
};
use pulse_core::ports::SearchQuery;
use pulse_core::services::SendRequest;
use pulse_core::testing::{
    FakeAuthenticator, FakeServerFinder, FakeUnsubscriber, InMemoryMailServer, InMemorySecretStore,
    RecordingNotifier,
};
use pulse_core::{AccountId, ConversationId, Secret, Timestamp};
use pulse_runtime::{Adapters, PulseRuntime};

const ANNA: &str = "anna.zqowner@pulse.example";
const BEN: &str = "ben.zqpeer@pulse.example";
const PASSWORD: &str = "zqpassword";

/// One word per kind of data, so a failure says what leaked. Lower case:
/// the search index folds case.
const MARKERS: [&str; 14] = [
    "zqowner",
    "zqpeer",
    "zqpassword",
    "zqhost",
    "zqname",
    "zqsubject",
    "zqincoming",
    "zqhtml",
    "zqfilename",
    "zqcontent",
    "zqsent",
    "zqupload",
    "zqdraft",
    "zqreply",
];

fn world() -> (Arc<InMemoryMailServer>, Adapters) {
    let server = InMemoryMailServer::new();
    server.add_user(ANNA, &Secret::from(PASSWORD.to_owned()));
    let raw = "From: Ben zqname <ben.zqpeer@pulse.example>\r\n\
        To: anna.zqowner@pulse.example\r\n\
        Subject: About zqsubject\r\n\
        Message-ID: <marker-1@pulse.example>\r\n\
        Date: Fri, 18 Dec 2026 10:00:00 +0000\r\n\
        MIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=mix\r\n\
        \r\n\
        --mix\r\n\
        Content-Type: multipart/alternative; boundary=alt\r\n\
        \r\n\
        --alt\r\n\
        Content-Type: text/plain; charset=utf-8\r\n\
        \r\n\
        Hello zqincoming\r\n\
        --alt\r\n\
        Content-Type: text/html; charset=utf-8\r\n\
        \r\n\
        <p>Hello zqhtml</p>\r\n\
        --alt--\r\n\
        --mix\r\n\
        Content-Type: application/octet-stream\r\n\
        Content-Disposition: attachment; filename=\"zqfilename.bin\"\r\n\
        \r\n\
        zqcontent\r\n\
        --mix--\r\n";
    server
        .deliver(
            ANNA,
            "INBOX",
            raw.as_bytes(),
            Some(Timestamp::from_millis(1_797_588_000_000)),
        )
        .unwrap();
    let server = Arc::new(server);
    let adapters = Adapters {
        secrets: Arc::new(InMemorySecretStore::new()),
        transport: server.clone(),
        finder: Arc::new(FakeServerFinder::new()),
        unsubscriber: Arc::new(FakeUnsubscriber::new()),
        authenticator: Arc::new(FakeAuthenticator::new()),
        notifier: Arc::new(RecordingNotifier::new()),
    };
    (server, adapters)
}

fn anna() -> NewAccount {
    let endpoint = |port| {
        Some(Endpoint {
            host: "zqhost.pulse.example".into(),
            port,
            security: Security::Tls,
        })
    };
    NewAccount {
        address: ANNA.into(),
        display_name: Some("Anna".into()),
        provider: ProviderKind::Generic,
        imap: endpoint(993),
        smtp: endpoint(465),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from(PASSWORD.to_owned())),
    }
}

/// Polls `check` for up to ten seconds of real time.
fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the core finds `word`: the marker really is stored, so its
/// absence from the files means something.
fn finds(runtime: &PulseRuntime, word: &str) -> bool {
    let hits = runtime
        .handle()
        .block_on(runtime.pulse().search(SearchQuery::new(word)))
        .unwrap();
    !hits.is_empty()
}

async fn send_and_draft(pulse: &dyn Pulse, account: AccountId, chat: ConversationId) {
    let file = pulse
        .attach_file(
            "notes.bin".into(),
            "application/octet-stream".into(),
            b"zqupload".to_vec(),
        )
        .await
        .unwrap();
    pulse
        .send_message(SendRequest {
            conversation: chat,
            body_text: "On my way, zqsent".into(),
            bcc: Vec::new(),
            attachments: vec![file],
            reply_to: None,
            forward_of: None,
            encrypted: false,
            reveals_encrypted: false,
            draft_revision: None,
            send_at: None,
            from: None,
            to: None,
            unsigned: false,
        })
        .await
        .unwrap();
    pulse
        .save_draft(Draft {
            conversation_id: chat,
            account_id: account,
            body_text: "Not yet, zqdraft".into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            updated_at: Timestamp::from_millis(1_000),
            from: None,
            to: None,
            unsigned: false,
        })
        .await
        .unwrap();
}

/// Downloads every attachment of the conversation into the cache.
async fn download_all(pulse: &dyn Pulse, chat: ConversationId) -> usize {
    let page = pulse.conversation_page(chat, None, 50).await.unwrap();
    let mut downloaded = 0;
    for attachment in page.iter().flat_map(|view| &view.message.attachments) {
        pulse.download_attachment(attachment.id).await.unwrap();
        downloaded += 1;
    }
    downloaded
}

fn files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// The markers in any file under `dir` (any letter case) or in the
/// files' names, and the names of all files looked at.
fn leaks(dir: &Path) -> (Vec<String>, Vec<String>) {
    let mut all = Vec::new();
    files(dir, &mut all);
    let mut leaked = Vec::new();
    let mut names = Vec::new();
    for path in all {
        let name = path.strip_prefix(dir).unwrap().display().to_string();
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.extend(name.bytes());
        bytes.make_ascii_lowercase();
        for marker in MARKERS {
            if bytes.windows(marker.len()).any(|w| w == marker.as_bytes()) {
                leaked.push(format!("{marker} in {name}"));
            }
        }
        names.push(name);
    }
    (leaked, names)
}

#[test]
fn nothing_the_user_reads_or_writes_is_on_disk_in_the_clear() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let log_guard = pulse_runtime::init_logging(&root.path().join("logs")).unwrap();
    let (server, adapters) = world();
    let runtime = PulseRuntime::start(&data, adapters).unwrap();
    let pulse = runtime.pulse();
    let handle = runtime.handle();

    let account = handle.block_on(pulse.add_account(anna())).unwrap();
    wait_for("the message", || finds(&runtime, "zqincoming"));
    // The server's reply is stored with the job; it can quote anything.
    server.push_send_outcome(SendOutcome::Permanent("550 no, zqreply".into()));
    let chat = handle.block_on(async {
        let chat = pulse.start_chat(account, BEN.into(), None).await.unwrap();
        send_and_draft(pulse.as_ref(), account, chat).await;
        chat
    });
    wait_for("the refused send", || {
        let page = handle.block_on(pulse.conversation_page(chat, None, 50));
        page.unwrap().iter().any(|view| {
            let job = view.outbox.as_ref();
            let error = job.and_then(|job| job.last_error.as_deref());
            view.message.status == MessageStatus::Failed
                && error.is_some_and(|text| text.contains("zqreply"))
        })
    });
    wait_for("the sent text", || finds(&runtime, "zqsent"));
    assert!(finds(&runtime, "zqsubject"));
    assert!(handle.block_on(download_all(pulse.as_ref(), chat)) >= 1);
    // Failures log more than successes do.
    server.set_offline(true);
    pulse.sync_now(None);
    wait_for("the failed sync", || {
        let accounts = handle.block_on(pulse.accounts()).unwrap();
        accounts[0].activity == AccountActivity::Offline
    });

    let (leaked, names) = leaks(root.path());
    assert!(leaked.is_empty(), "while running: {leaked:?}");
    assert!(names.iter().any(|name| name.ends_with("-wal")), "{names:?}");
    assert!(names.iter().any(|name| name.contains("blobs")), "{names:?}");

    drop(pulse);
    runtime.shutdown();
    drop(log_guard);
    let (leaked, names) = leaks(root.path());
    assert!(leaked.is_empty(), "after closing: {leaked:?}");
    let log = names.iter().find(|name| name.starts_with("logs")).unwrap();
    assert!(std::fs::metadata(root.path().join(log)).unwrap().len() > 0);

    // The scan does find a marker that is there.
    std::fs::write(data.join("control"), "..ZQsent..").unwrap();
    assert_eq!(leaks(root.path()).0, ["zqsent in data/control"]);
}
