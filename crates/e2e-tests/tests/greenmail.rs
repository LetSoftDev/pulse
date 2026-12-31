//! Sync and outbox end to end against GreenMail (ADR 0007), with the real
//! adapters: `pulse-email`, `pulse-mime`, `pulse-storage`. Run with
//! `cargo xtask test-integration`.
//!
//! Anna sends Ben a message from Pulse; both accounts live in one store,
//! as in a Pulse with two accounts. Ben's worker must store it once,
//! Anna's copy in her Sent folder must be on the server, her local copy
//! must stay one message, and a restart of the workers must not store
//! anything twice.

#![allow(clippy::unwrap_used, missing_docs)]

use std::sync::Arc;
use std::time::Duration;

use pulse_core::events::{CoreEvent, EventBus, EventStream};
use pulse_core::model::{Account, AuthMethod, Endpoint, SecretRef, Security};
use pulse_core::ports::{
    AccountRepo, ConversationRepo, MessageRepo, Store, SyncStateRepo, WorkerControl,
};
use pulse_core::services::{
    CredentialService, KeyService, MailReader, MailWriter, SendRequest, SendService,
};
use pulse_core::testing::fixtures::{account_at, mailbox};
use pulse_core::testing::{
    FakeAuthenticator, InMemoryBlobStore, InMemorySecretStore, RecordingNotifier, no_address_book,
    no_app_lock,
};
use pulse_core::{AccountId, Secret};
use pulse_email::{EmailTransport, TlsTrust, TransportConfig};
use pulse_mime::MailCodec;
use pulse_openpgp::PgpEngine;
use pulse_runtime::SystemClock;
use pulse_storage::SqliteStore;
use pulse_sync::{Supervisor, SyncContext, SyncSettings};
use support::{env, greenmail_certificate, port, raw_imap};

mod support;

fn greenmail_account(address: &str, host: &str) -> Account {
    let mut account = account_at(address);
    account.auth = AuthMethod::Password(SecretRef::for_account(account.id));
    account.imap = Endpoint {
        host: host.to_owned(),
        port: port("PULSE_GREENMAIL_IMAPS"),
        security: Security::Tls,
    };
    account.smtp = Endpoint {
        host: host.to_owned(),
        port: port("PULSE_GREENMAIL_SMTPS"),
        security: Security::Tls,
    };
    account.history_days = Some(30);
    account
}

async fn messages_of(store: &SqliteStore, account: AccountId) -> Vec<String> {
    let mut ids = Vec::new();
    for folder in ["INBOX", "Sent"] {
        let _ = store.cursor(account, folder).await.unwrap();
    }
    let peers = ["anna@pulse.example", "ben@pulse.example"];
    for peer in peers {
        let chat = store
            .open_direct(
                account,
                &mailbox(peer, None),
                pulse_core::Timestamp::from_millis(0),
            )
            .await;
        if let Ok(chat) = chat {
            for message in store.messages_page(chat.id, None, 100).await.unwrap() {
                ids.push(message.message_id_header);
            }
        }
    }
    ids.sort();
    ids
}

/// Waits until every account in `accounts` reported a finished sync pass
/// on `events` (or `Resynced`, which may hide one).
async fn wait_for_passes(events: &mut EventStream, accounts: &[AccountId]) {
    let mut left: Vec<AccountId> = accounts.to_vec();
    let waiting = async {
        while !left.is_empty() {
            match events.recv().await {
                Some(CoreEvent::SyncProgress { account }) => left.retain(|a| *a != account),
                Some(CoreEvent::Resynced) => left.clear(),
                Some(_) => {}
                None => panic!("the event bus closed"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), waiting)
        .await
        .expect("a sync pass of every account");
}

async fn wait_for<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..300 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs GreenMail: cargo xtask test-integration"]
async fn a_sent_message_is_synced_once_and_a_restart_adds_nothing() {
    let host = env("PULSE_GREENMAIL_HOST");
    let pin = greenmail_certificate(&host, port("PULSE_GREENMAIL_IMAPS")).await;
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let blobs = Arc::new(InMemoryBlobStore::new());
    let clock = Arc::new(SystemClock);
    let secrets = Arc::new(InMemorySecretStore::new());
    let openpgp = Arc::new(PgpEngine);
    let keys = Arc::new(KeyService::new(
        store.clone(),
        secrets.clone(),
        openpgp.clone(),
        clock.clone(),
    ));
    let reader = Arc::new(MailReader::new(
        store.clone(),
        Arc::new(MailCodec),
        openpgp.clone(),
        keys.clone(),
        clock.clone(),
    ));
    let writer = Arc::new(MailWriter::new(
        store.clone(),
        blobs.clone(),
        Arc::new(MailCodec),
        openpgp,
        keys,
        reader.clone(),
        clock.clone(),
    ));
    let credentials = Arc::new(CredentialService::new(
        secrets,
        Arc::new(FakeAuthenticator::new()),
        clock.clone(),
    ));
    let anna = greenmail_account("anna@pulse.example", &host);
    let ben = greenmail_account("ben@pulse.example", &host);
    for (login, password) in [
        ("anna@pulse.example", "anna-pw"),
        ("ben@pulse.example", "ben-pw"),
    ] {
        // `NO` when a run before this one on the same container made it.
        raw_imap(&host, login, password, &["CREATE Sent"]).await;
    }
    for (account, password) in [(&anna, "anna-pw"), (&ben, "ben-pw")] {
        store.insert_account(account).await.unwrap();
        credentials
            .save_password(account, &Secret::from(password.to_owned()))
            .await
            .unwrap();
    }
    let events = EventBus::default();
    let ctx = Arc::new(SyncContext {
        store: store.clone(),
        blobs: blobs.clone(),
        transport: Arc::new(EmailTransport::new(TransportConfig {
            trust: TlsTrust::Pinned(pin),
            ..TransportConfig::default()
        })),
        reader,
        writer: writer.clone(),
        credentials,
        clock: clock.clone(),
        events: events.clone(),
        notifier: Arc::new(RecordingNotifier::new()),
        address_book: no_address_book(store.clone()),
        app_lock: no_app_lock(store.clone()),
        settings: SyncSettings {
            idle_wait: Duration::from_secs(30),
            ..SyncSettings::default()
        },
    });

    let workers = Supervisor::start(ctx.clone());
    workers.start_account(anna.id).await.unwrap();
    workers.start_account(ben.id).await.unwrap();
    let send = SendService::new(
        store.clone(),
        blobs.clone(),
        writer,
        workers.clone(),
        clock.clone(),
        events.clone(),
    );
    let chat = store
        .open_direct(anna.id, &mailbox("ben@pulse.example", None), clock_now())
        .await
        .unwrap();
    let job = send
        .send(SendRequest {
            conversation: chat.id,
            body_text: "Hello Ben, the plan is attached.".into(),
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
        })
        .await
        .unwrap();

    use pulse_core::ports::OutboxRepo;
    // GreenMail keeps mail between runs on one container: count this
    // run's messages by their Message-ID.
    let sent_id = store.outbox_job(job).await.unwrap().message_id_header;
    let count = |ids: &[String], id: &str| ids.iter().filter(|i| *i == id).count();
    wait_for("Anna's job done", || async {
        store.outbox_job(job).await.is_err()
    })
    .await;
    // The job ends only after the copy to Sent: it is on the server.
    let search = raw_imap(
        &host,
        "anna@pulse.example",
        "anna-pw",
        &[
            "SELECT Sent",
            format!("UID SEARCH HEADER Message-ID \"{sent_id}\"").as_str(),
        ],
    )
    .await;
    let found = search
        .lines()
        .find_map(|line| line.strip_prefix("* SEARCH"))
        .unwrap_or_default();
    assert_eq!(
        found.split_whitespace().count(),
        1,
        "one copy in Sent: {search}"
    );
    wait_for("Ben has it", || async {
        count(&messages_of(&store, ben.id).await, &sent_id) == 1
    })
    .await;
    // Ben answers in his chat with Anna, which sync created.
    let ben_chat = store
        .open_direct(ben.id, &mailbox("anna@pulse.example", None), clock_now())
        .await
        .unwrap();
    let reply = send
        .send(SendRequest {
            conversation: ben_chat.id,
            body_text: "Thanks, Anna!".into(),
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
        })
        .await
        .unwrap();
    let reply_id = store.outbox_job(reply).await.unwrap().message_id_header;
    wait_for("Ben's job done", || async {
        store.outbox_job(reply).await.is_err()
    })
    .await;
    wait_for("Anna has the reply", || async {
        count(&messages_of(&store, anna.id).await, &reply_id) == 1
    })
    .await;
    let anna_before = messages_of(&store, anna.id).await;
    let ben_before = messages_of(&store, ben.id).await;
    for id in [&sent_id, &reply_id] {
        assert_eq!(count(&anna_before, id), 1, "once for Anna");
        assert_eq!(count(&ben_before, id), 1, "once for Ben");
    }
    let ben_cursor = store.cursor(ben.id, "INBOX").await.unwrap().unwrap();

    workers.shutdown().await;
    let mut passes = events.subscribe();
    let restarted = Supervisor::start(ctx.clone());
    restarted.start_account(anna.id).await.unwrap();
    restarted.start_account(ben.id).await.unwrap();
    wait_for_passes(&mut passes, &[anna.id, ben.id]).await;
    restarted.sync_now(None);
    wait_for_passes(&mut passes, &[anna.id, ben.id]).await;
    assert_eq!(messages_of(&store, anna.id).await, anna_before);
    assert_eq!(messages_of(&store, ben.id).await, ben_before);
    let after = store.cursor(ben.id, "INBOX").await.unwrap().unwrap();
    assert_eq!(after.uidvalidity, ben_cursor.uidvalidity);
    assert!(after.high_uid >= ben_cursor.high_uid);
    restarted.shutdown().await;
    let _: &dyn Store = store.as_ref();
}

fn clock_now() -> pulse_core::Timestamp {
    use pulse_core::ports::Clock;
    SystemClock.now()
}
