//! Tests of [`PulseRuntime`](super::PulseRuntime) that need the
//! crate-private storage opener. Plain tests: `start` and `shutdown`
//! block, as they do on the app's main thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pulse_core::facade::{NewAccount, SignIn};
use pulse_core::model::{AutoLock, Draft, Endpoint, ProviderKind, SecretRef, Security};
use pulse_core::ports::{AccountRepo, BlobStore, SecretStore};
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemoryMailServer, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::{CoreError, Secret, Timestamp};

use super::{PulseRuntime, chosen_lock};
use crate::Adapters;
use crate::storage::open_storage;

const ANNA: &str = "anna@pulse.example";

fn adapters(secrets: &Arc<InMemorySecretStore>, server: &Arc<InMemoryMailServer>) -> Adapters {
    Adapters {
        secrets: secrets.clone(),
        transport: server.clone(),
        finder: Arc::new(FakeServerFinder::new()),
        unsubscriber: Arc::new(FakeUnsubscriber::new()),
        authenticator: Arc::new(FakeAuthenticator::new()),
        notifier: Arc::new(RecordingNotifier::new()),
        address_book: Arc::new(FakeAddressBook::new()),
        owner_check: Arc::new(FakeOwnerCheck::new()),
    }
}

fn endpoint(host: &str) -> Option<Endpoint> {
    Some(Endpoint {
        host: host.into(),
        port: 993,
        security: Security::Tls,
    })
}

/// A current-thread runtime for the storage calls between two starts.
fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn anna() -> NewAccount {
    NewAccount {
        address: ANNA.into(),
        display_name: None,
        provider: ProviderKind::Generic,
        imap: endpoint("imap.pulse.example"),
        smtp: endpoint("smtp.pulse.example"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from("anna-pw".to_owned())),
    }
}

fn world() -> (Arc<InMemorySecretStore>, Arc<InMemoryMailServer>) {
    let server = InMemoryMailServer::new();
    server.add_user(ANNA, &Secret::from("anna-pw".to_owned()));
    (Arc::new(InMemorySecretStore::new()), Arc::new(server))
}

/// Files no row refers to (attached but never saved, or left by a crash)
/// are deleted at start; a saved draft's file stays.
#[test]
fn orphan_files_are_removed_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let (secrets, server) = world();
    let runtime = PulseRuntime::start(dir.path(), adapters(&secrets, &server)).unwrap();
    let pulse = runtime.pulse();
    let (kept, unsaved) = runtime.handle().block_on(async {
        let id = pulse.add_account(anna()).await.unwrap();
        let chat = pulse
            .start_chat(id, "ben@pulse.example".into(), None)
            .await
            .unwrap();
        let attach =
            |name: &str| pulse.attach_file(name.into(), "text/plain".into(), b"text".to_vec());
        let kept = attach("kept.txt").await.unwrap();
        let unsaved = attach("unsaved.txt").await.unwrap();
        let mut draft = pulse.draft(chat).await.unwrap().unwrap_or(Draft {
            conversation_id: chat,
            account_id: id,
            body_text: String::new(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            updated_at: Timestamp::from_millis(0),
            from: None,
            to: None,
            unsigned: false,
        });
        draft.body_text = "later".into();
        draft.attachments = vec![kept.clone()];
        pulse.save_draft(draft).await.unwrap();
        (kept.blob, unsaved.blob)
    });
    drop(pulse);
    runtime.shutdown();
    let leftover = block_on(async {
        let data = open_storage(dir.path(), secrets.as_ref()).await.unwrap();
        data.blobs.put(b"left by a crash").await.unwrap()
    });

    PulseRuntime::start(dir.path(), adapters(&secrets, &server))
        .unwrap()
        .shutdown();

    block_on(async {
        let data = open_storage(dir.path(), secrets.as_ref()).await.unwrap();
        assert_eq!(data.blobs.get(kept).await.unwrap(), b"text");
        for orphan in [unsaved, leftover] {
            assert!(matches!(
                data.blobs.get(orphan).await,
                Err(CoreError::NotFound(_))
            ));
        }
    });
}

#[test]
fn a_deletion_left_by_a_crash_is_finished_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(InMemorySecretStore::new());
    let server = InMemoryMailServer::new();
    server.add_user(ANNA, &Secret::from("anna-pw".to_owned()));
    let server = Arc::new(server);
    let runtime = PulseRuntime::start(dir.path(), adapters(&secrets, &server)).unwrap();
    let new = NewAccount {
        address: ANNA.into(),
        display_name: None,
        provider: ProviderKind::Generic,
        imap: endpoint("imap.pulse.example"),
        smtp: endpoint("smtp.pulse.example"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from("anna-pw".to_owned())),
    };
    let id = runtime
        .handle()
        .block_on(runtime.pulse().add_account(new))
        .unwrap();
    runtime.shutdown();
    // The state a crash in the middle of `remove_account` leaves.
    block_on(async {
        let data = open_storage(dir.path(), secrets.as_ref()).await.unwrap();
        data.store.begin_account_deletion(id).await.unwrap();
    });

    let runtime = PulseRuntime::start(dir.path(), adapters(&secrets, &server)).unwrap();

    let secret = SecretRef::for_account(id);
    let deadline = Instant::now() + Duration::from_secs(10);
    while block_on(secrets.get(&secret)).unwrap().is_some() {
        assert!(Instant::now() < deadline, "the deletion was never finished");
        std::thread::sleep(Duration::from_millis(20));
    }
    runtime.shutdown();
    block_on(async {
        let data = open_storage(dir.path(), secrets.as_ref()).await.unwrap();
        assert!(
            data.store
                .accounts_being_deleted()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(matches!(
            data.store.account(id).await,
            Err(CoreError::NotFound(_))
        ));
    });
}

#[test]
fn a_choice_that_cannot_be_read_does_not_turn_the_lock_off() {
    assert_eq!(chosen_lock(Ok(AutoLock::Off)), AutoLock::Off);
    let unknown = Err(CoreError::Storage("a value of a newer Pulse".into()));
    assert_ne!(chosen_lock(unknown), AutoLock::Off);
}
