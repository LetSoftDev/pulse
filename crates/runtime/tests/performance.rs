//! How long the everyday actions take with 10 000 messages stored
//! (AC-06, spec §9): a search under 500 ms, a page of a conversation under
//! 300 ms. Timing depends on the machine, so this is no CI gate: run it
//! with `cargo xtask bench` (an optimised build).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pulse_core::facade::Pulse;
use pulse_core::model::{AttachmentMeta, Category, IncomingMessage, SecretRef};
use pulse_core::ports::{AccountRepo, MessageRepo, SearchFrom, SearchQuery, SecretStore};
use pulse_core::testing::fixtures::{OWNER, account, addr, batch, incoming};
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemoryMailServer, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::views::{ChatListQuery, FileQuery};
use pulse_core::{ConversationId, Secret, Timestamp};
use pulse_runtime::{Adapters, PulseRuntime};
use pulse_storage::{MasterKey, lock_data_dir, open_data_dir};

const MESSAGES: usize = 10_000;
/// Every fifth message is Anna's, so one conversation is long (2 000).
const BUSY_SHARE: usize = 5;
/// Every third message has a file.
const FILE_SHARE: usize = 3;
/// The other messages come from this many people.
const PEOPLE: usize = 300;
/// What the chat window asks for at a time.
const PAGE: u32 = 50;
const SEARCH_LIMIT: Duration = Duration::from_millis(500);
const PAGE_LIMIT: Duration = Duration::from_millis(300);

const WORDS: [&str; 24] = [
    "meeting",
    "invoice",
    "thursday",
    "garden",
    "window",
    "coffee",
    "ticket",
    "contract",
    "photo",
    "station",
    "dinner",
    "project",
    "встреча",
    "договор",
    "четверг",
    "отчёт",
    "билет",
    "вокзал",
    "ужин",
    "погода",
    "завтра",
    "квартира",
    "музыка",
    "письмо",
];

/// Message `n`: about 300 words that vary from message to message, `common`
/// in every one and `rare` in one of a thousand.
fn message(n: usize) -> IncomingMessage {
    let from = if n.is_multiple_of(BUSY_SHARE) {
        "anna@pulse.example".to_owned()
    } else {
        format!("person{}@pulse.example", n % PEOPLE)
    };
    let minute = 60_000 * i64::try_from(n).unwrap();
    let date = 1_780_000_000_000 + minute;
    let mut message = incoming(&format!("bench-{n}@pulse.example"), &from, &[OWNER], date);
    let mut words: Vec<&str> = (0..300)
        .map(|i| WORDS[(n * 7 + i * i + i * (n % 11)) % WORDS.len()])
        .collect();
    words.push("common");
    if n.is_multiple_of(1_000) {
        words.push("rare");
    }
    message.body_text = words.join(" ");
    if n.is_multiple_of(FILE_SHARE) {
        message.attachments.push(AttachmentMeta {
            part_path: "2".into(),
            file_name: format!("{} {n}.pdf", WORDS[n % WORDS.len()]),
            mime_type: "application/pdf".into(),
            size: 1_000,
        });
    }
    message.subject = Some(format!("{} {n}", WORDS[n % WORDS.len()]));
    message
}

/// Fills the data directory as a finished first sync would.
async fn seed(dir: &Path, secrets: &InMemorySecretStore) {
    let key = MasterKey::generate().unwrap();
    let secret = Secret::new(key.expose_bytes().to_vec());
    secrets
        .put(&SecretRef::master_key(), &secret)
        .await
        .unwrap();
    let data = open_data_dir(lock_data_dir(dir).unwrap(), &key).unwrap();
    let account = account();
    data.store.insert_account(&account).await.unwrap();
    let all: Vec<IncomingMessage> = (0..MESSAGES).map(message).collect();
    for part in all.chunks(200) {
        data.store
            .ingest(&batch(&account, part.to_vec(), None))
            .await
            .unwrap();
    }
}

fn file_query(text: &str) -> FileQuery {
    FileQuery {
        text: text.to_owned(),
        kind: None,
        limit: 101,
    }
}

fn start(dir: &Path, secrets: Arc<InMemorySecretStore>) -> PulseRuntime {
    // Offline: only the stored data is measured.
    let server = InMemoryMailServer::new();
    server.set_offline(true);
    let adapters = Adapters {
        secrets,
        transport: Arc::new(server),
        finder: Arc::new(FakeServerFinder::new()),
        unsubscriber: Arc::new(FakeUnsubscriber::new()),
        authenticator: Arc::new(FakeAuthenticator::new()),
        notifier: Arc::new(RecordingNotifier::new()),
        address_book: Arc::new(FakeAddressBook::new()),
        owner_check: Arc::new(FakeOwnerCheck::new()),
    };
    PulseRuntime::start(dir, adapters).unwrap()
}

/// The slowest of ten runs (the first one included: nothing is cached
/// yet), printed next to its limit.
async fn slowest<F: Future<Output = usize>>(
    what: &str,
    limit: Duration,
    expected: usize,
    run: impl Fn() -> F,
) -> bool {
    let mut worst = Duration::ZERO;
    for _ in 0..10 {
        let started = Instant::now();
        let found = run().await;
        worst = worst.max(started.elapsed());
        assert_eq!(found, expected, "{what}");
    }
    println!("{what:<44} {worst:>10.1?}  (limit {limit:?})");
    worst <= limit
}

async fn measure(pulse: &dyn Pulse) -> bool {
    let list = || async {
        let query = ChatListQuery::new(Category::Chat);
        pulse.chat_list(query).await.unwrap()
    };
    let chats = list().await;
    let anna: ConversationId = chats
        .iter()
        .find(|item| {
            item.title
                .as_deref()
                .is_some_and(|title| title.contains("anna"))
        })
        .unwrap()
        .conversation_id;
    let page = usize::try_from(PAGE).unwrap();
    let middle = {
        let mut before = None;
        for _ in 0..20 {
            let page = pulse.conversation_page(anna, before, PAGE).await.unwrap();
            before = page.first().map(|view| view.message.id);
        }
        before
    };
    let search = |text: &'static str| {
        move || async move { pulse.search(SearchQuery::new(text)).await.unwrap().len() }
    };
    let hits = usize::try_from(SearchQuery::DEFAULT_LIMIT).unwrap();
    let mut ok = slowest("chat list", PAGE_LIMIT, chats.len(), || async {
        list().await.len()
    })
    .await;
    ok &= slowest(
        "newest page of 2 000 messages",
        PAGE_LIMIT,
        page,
        || async {
            pulse
                .conversation_page(anna, None, PAGE)
                .await
                .unwrap()
                .len()
        },
    )
    .await;
    ok &= slowest("page 1 000 messages back", PAGE_LIMIT, page, || async {
        let older = pulse.conversation_page(anna, middle, PAGE).await.unwrap();
        older.len()
    })
    .await;
    ok &= slowest("search: in 10 messages", SEARCH_LIMIT, 10, search("rare")).await;
    ok &= slowest(
        "search: in every message",
        SEARCH_LIMIT,
        hits,
        search("common"),
    )
    .await;
    ok &= slowest("search: one letter typed", SEARCH_LIMIT, hits, search("в")).await;
    ok &= slowest(
        "search: the newest hit of every chat",
        SEARCH_LIMIT,
        hits.min(chats.len()),
        || async {
            let query = SearchQuery::new("в").newest_per_chat();
            pulse.search(query).await.unwrap().len()
        },
    )
    .await;
    ok &= slowest("search: who wrote it", SEARCH_LIMIT, 20, || async {
        let query = SearchQuery::new("в");
        pulse.search_senders(query).await.unwrap().len()
    })
    .await;
    ok &= slowest("search: with every filter", SEARCH_LIMIT, 1, || async {
        let mut query = SearchQuery::new("common").newest_per_chat();
        query.from = Some(SearchFrom::Sender(addr("anna@pulse.example")));
        query.after = Some(Timestamp::from_millis(1));
        query.before = Some(Timestamp::from_millis(i64::MAX));
        query.with_files = true;
        pulse.search(query).await.unwrap().len()
    })
    .await;
    let page = pulse.conversation_page(anna, None, 20).await.unwrap();
    for view in &page {
        pulse.set_starred(view.message.id, true).await.unwrap();
    }
    let starred = page.len();
    ok &= slowest(
        "search: starred, no words",
        SEARCH_LIMIT,
        starred,
        || async {
            let query = SearchQuery {
                starred: true,
                ..SearchQuery::new("")
            };
            pulse.search(query).await.unwrap().len()
        },
    )
    .await;
    ok &= slowest("files: the newest hundred", SEARCH_LIMIT, 101, || async {
        pulse.files(file_query("")).await.unwrap().len()
    })
    .await;
    ok &= slowest("files: a name nobody used", SEARCH_LIMIT, 0, || async {
        pulse.files(file_query("ничего")).await.unwrap().len()
    })
    .await;
    ok &= slowest(
        "search: two words",
        SEARCH_LIMIT,
        hits,
        search("договор common"),
    )
    .await;
    ok &= slowest(
        "search inside the long conversation",
        SEARCH_LIMIT,
        hits,
        || async {
            let query = SearchQuery::new("common").in_conversation(anna);
            pulse.search(query).await.unwrap().len()
        },
    )
    .await;
    ok
}

#[test]
#[ignore = "timing, not a CI gate: cargo xtask bench"]
fn bench_ten_thousand_messages() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(InMemorySecretStore::new());
    let started = Instant::now();
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(seed(dir.path(), &secrets));
    println!("stored {MESSAGES} messages in {:.1?}", started.elapsed());
    let started = Instant::now();
    let runtime = start(dir.path(), secrets);
    println!("Pulse started in {:.1?}", started.elapsed());
    let within = runtime.handle().block_on(measure(runtime.pulse().as_ref()));
    runtime.shutdown();
    assert!(within, "slower than AC-06 allows (see the table)");
}
