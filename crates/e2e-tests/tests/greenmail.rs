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

use std::sync::{Arc, Mutex};
use std::time::Duration;

use pulse_core::events::{CoreEvent, EventBus, EventStream};
use pulse_core::model::{Account, AuthMethod, Endpoint, SecretRef, Security};
use pulse_core::ports::{
    AccountRepo, ConversationRepo, MessageRepo, Store, SyncStateRepo, WorkerControl,
};
use pulse_core::services::{CredentialService, SendRequest, SendService};
use pulse_core::testing::fixtures::{account_at, mailbox};
use pulse_core::testing::{
    FakeAuthenticator, InMemoryBlobStore, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::{AccountId, Secret};
use pulse_email::{EmailTransport, TlsTrust, TransportConfig, certificate_sha256};
use pulse_mime::MailCodec;
use pulse_runtime::SystemClock;
use pulse_storage::SqliteStore;
use pulse_sync::{Supervisor, SyncContext, SyncSettings};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set: run `cargo xtask test-integration`"))
}

fn port(name: &str) -> u16 {
    env(name).parse().unwrap()
}

#[derive(Debug)]
struct Recorder {
    seen: Mutex<Option<Vec<u8>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.seen.lock().unwrap() = Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

async fn greenmail_certificate(host: &str, imaps: u16) -> [u8; 32] {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let recorder = Arc::new(Recorder {
        seen: Mutex::new(None),
        provider: Arc::clone(&provider),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((host, imaps)).await.unwrap();
    let name = ServerName::try_from(host.to_owned()).unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .unwrap();
    let der = recorder.seen.lock().unwrap().clone().unwrap();
    certificate_sha256(&der)
}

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

/// Runs `commands` as `login` over plain IMAP, one tagged command each,
/// and returns everything the server answered. GreenMail has no Sent
/// folder until a client creates one.
async fn raw_imap(host: &str, login: &str, password: &str, commands: &[&str]) -> String {
    let tcp = tokio::net::TcpStream::connect((host, port("PULSE_GREENMAIL_IMAP")))
        .await
        .unwrap();
    let (read, mut write) = tcp.into_split();
    let mut read = BufReader::new(read);
    let mut answer = String::new();
    read.read_line(&mut answer).await.unwrap(); // greeting
    let login = format!("LOGIN {login} {password}");
    for (n, command) in std::iter::once(login.as_str())
        .chain(commands.iter().copied())
        .chain(["LOGOUT"])
        .enumerate()
    {
        let tag = format!("t{n}");
        write
            .write_all(format!("{tag} {command}\r\n").as_bytes())
            .await
            .unwrap();
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                return answer;
            }
            answer.push_str(&line);
            if line.starts_with(&format!("{tag} ")) {
                break;
            }
        }
    }
    answer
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
    let credentials = Arc::new(CredentialService::new(
        Arc::new(InMemorySecretStore::new()),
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
        codec: Arc::new(MailCodec),
        credentials,
        clock: clock.clone(),
        events: events.clone(),
        notifier: Arc::new(RecordingNotifier::new()),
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
        Arc::new(MailCodec),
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
            draft_revision: None,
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
            draft_revision: None,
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
