//! `PulseRuntime::wipe` over the core's fakes and the real storage.
//! Plain tests: `wipe` blocks and must run on a plain thread, as it does
//! in the app.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pulse_core::facade::{NewAccount, Pulse, SignIn};
use pulse_core::model::{Endpoint, ProviderKind, SecretRef, Security};
use pulse_core::ports::SecretStore;
use pulse_core::services::SendRequest;
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemoryMailServer, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::{AccountId, Secret};
use pulse_runtime::{Adapters, PulseRuntime, WipeError, WipeScope};

const ANNA: &str = "anna@pulse.example";

struct World {
    secrets: Arc<InMemorySecretStore>,
    server: Arc<InMemoryMailServer>,
    notifier: Arc<RecordingNotifier>,
}

impl World {
    fn new() -> Self {
        let server = InMemoryMailServer::new();
        server.add_user(ANNA, &Secret::from("anna-pw".to_owned()));
        Self {
            secrets: Arc::new(InMemorySecretStore::new()),
            server: Arc::new(server),
            notifier: Arc::new(RecordingNotifier::new()),
        }
    }

    fn start(&self, dir: &Path) -> PulseRuntime {
        let adapters = Adapters {
            secrets: self.secrets.clone(),
            transport: self.server.clone(),
            finder: Arc::new(FakeServerFinder::new()),
            unsubscriber: Arc::new(FakeUnsubscriber::new()),
            authenticator: Arc::new(FakeAuthenticator::new()),
            notifier: self.notifier.clone(),
            address_book: Arc::new(FakeAddressBook::new()),
            owner_check: Arc::new(FakeOwnerCheck::new()),
        };
        PulseRuntime::start(dir, adapters).unwrap()
    }

    fn has(&self, name: &SecretRef) -> bool {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(self.secrets.get(name)).unwrap().is_some()
    }
}

fn add_anna(runtime: &PulseRuntime) -> AccountId {
    let endpoint = |host: &str| {
        Some(Endpoint {
            host: host.into(),
            port: 993,
            security: Security::Tls,
        })
    };
    let account = NewAccount {
        address: ANNA.into(),
        display_name: None,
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

/// A data directory (inside a temporary parent) with Anna's account.
fn started(
    world: &World,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    PulseRuntime,
    AccountId,
) {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("data");
    let runtime = world.start(&dir);
    let anna = add_anna(&runtime);
    (parent, dir, runtime, anna)
}

#[test]
fn wipe_deletes_secrets_and_data() {
    let world = World::new();
    let (_parent, dir, mut runtime, anna) = started(&world);
    assert!(world.has(&SecretRef::for_account(anna)));

    runtime.wipe(WipeScope::WithMasterKey).unwrap();

    assert!(world.secrets.is_empty(), "no sign-in and no master key");
    assert!(!dir.exists());
    assert_eq!(world.notifier.withdrawals(), 1, "no notice quotes mail");
}

/// Closing Pulse sends what waits for the undo window; a wipe must not.
#[test]
fn wipe_sends_nothing_that_could_still_be_taken_back() {
    let world = World::new();
    let (_parent, _dir, mut runtime, anna) = started(&world);
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let to = "ben@pulse.example".to_owned();
        let request = SendRequest {
            conversation: pulse.start_chat(anna, to, None).await.unwrap(),
            body_text: "Never mind".into(),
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
        pulse.send_message(request).await.unwrap();
    });
    drop(pulse);

    runtime.wipe(WipeScope::WithMasterKey).unwrap();

    assert!(world.server.sent().is_empty());
}

#[test]
fn wipe_can_keep_the_master_key() {
    let world = World::new();
    let (_parent, dir, mut runtime, anna) = started(&world);

    runtime.wipe(WipeScope::KeepMasterKey).unwrap();

    assert!(!world.has(&SecretRef::for_account(anna)));
    assert!(world.has(&SecretRef::master_key()));
    assert!(!dir.exists());
}

#[test]
fn wipe_while_a_facade_handle_lives() {
    let world = World::new();
    let (_parent, dir, mut runtime, _) = started(&world);
    let kept: Arc<dyn Pulse> = runtime.pulse();

    runtime.wipe(WipeScope::WithMasterKey).unwrap();

    assert!(!dir.exists());
    drop(kept);
    assert!(!dir.exists(), "closing the database recreates nothing");
    // A new process, with a keychain store of its own: the wiped one is
    // closed to writes.
    World::new().start(&dir).shutdown();
}

/// A keychain write still running elsewhere (a `spawn_blocking` call
/// the workers' shutdown cannot abort, a sign-in finishing) lands after
/// the wipe began: it must fail, not leave a sign-in behind.
#[test]
fn a_late_keychain_write_leaves_nothing() {
    let world = World::new();
    let (_parent, _dir, mut runtime, anna) = started(&world);
    let name = SecretRef::for_account(anna);
    world.secrets.hold_writes(true);
    let writing = {
        let (secrets, name) = (world.secrets.clone(), name.clone());
        std::thread::spawn(move || {
            let late = Secret::from("late".to_owned());
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(secrets.put(&name, &late))
        })
    };

    runtime.wipe(WipeScope::WithMasterKey).unwrap();
    world.secrets.hold_writes(false);
    let late = writing.join().unwrap();

    assert!(late.is_err(), "the late write was refused");
    assert!(!world.has(&name));
    assert!(world.secrets.is_empty());
}

/// The window stays open after a wipe (it says what was left) and its
/// tasks run on Pulse's runtime: their timers must keep working until
/// Pulse quits and shuts the runtime down.
#[test]
fn the_runtime_runs_timers_after_a_wipe() {
    let world = World::new();
    let (_parent, _dir, mut runtime, _) = started(&world);
    // As the window does: entered once, before any wipe.
    let handle = runtime.handle();

    runtime.wipe(WipeScope::WithMasterKey).unwrap();

    handle.block_on(async { tokio::time::sleep(Duration::from_millis(1)).await });
    runtime.shutdown();
}

#[test]
fn a_keychain_failure_is_reported_and_the_data_still_goes() {
    let world = World::new();
    let (_parent, dir, mut runtime, _) = started(&world);
    world.secrets.set_denied(true);

    let result = runtime.wipe(WipeScope::WithMasterKey);

    assert!(matches!(result, Err(WipeError::Secrets(2))), "{result:?}");
    assert!(!dir.exists());
}

/// Files that cannot be deleted are reported with the keychain entries
/// left too, so the user hears of both.
#[cfg(unix)]
#[test]
fn a_files_failure_still_counts_the_keychain_entries_left() {
    use std::os::unix::fs::PermissionsExt as _;
    let world = World::new();
    let (_parent, dir, mut runtime, _) = started(&world);
    world.secrets.set_denied(true);
    let mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    // Nothing in a read-only folder can be unlinked.
    mode(0o500).unwrap();

    let result = runtime.wipe(WipeScope::WithMasterKey);

    mode(0o700).unwrap();
    assert!(
        matches!(
            result,
            Err(WipeError::Files {
                keychain_left: 2,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn wipe_inside_an_async_runtime_is_refused_without_deleting() {
    let world = World::new();
    let (_parent, dir, mut runtime, _) = started(&world);
    let outer = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();

    let result = outer.block_on(async { runtime.wipe(WipeScope::WithMasterKey) });

    assert!(
        matches!(result, Err(WipeError::InsideAsyncRuntime)),
        "{result:?}"
    );
    assert!(dir.join("pulse.db").is_file());
    assert!(world.has(&SecretRef::master_key()));
}
