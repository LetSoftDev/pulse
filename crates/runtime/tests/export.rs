//! An export made by one Pulse restored into another one's fresh data
//! directory, over the real storage and export file (ADR 0013) with the
//! core's network fakes. Plain tests: `start` and `shutdown` block, as
//! they do on the app's main thread.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::path::Path;
use std::sync::Arc;

use pulse_core::facade::{NewAccount, Pulse, SignIn};
use pulse_core::model::{Draft, Endpoint, ProviderKind, SecretRef, Security, Settings, Theme};
use pulse_core::ports::SecretStore;
use pulse_core::testing::{
    FakeAddressBook, FakeAuthenticator, FakeOwnerCheck, FakeServerFinder, FakeUnsubscriber,
    InMemoryMailServer, InMemorySecretStore, RecordingNotifier,
};
use pulse_core::{AccountId, Secret, Timestamp};
use pulse_runtime::{Adapters, PulseRuntime};

const ANNA: &str = "anna@pulse.example";
const BEN: &str = "ben@pulse.example";
const PASSWORD: &str = "anna-pw";
const PASSPHRASE: &str = "correct horse battery";
/// Draft text that must not show in the export file in the clear.
const DRAFT_TEXT: &str = "plaintext-marker: the plan for Friday";

/// One Mac's keychain plus the shared mail server.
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

fn add_anna(pulse: &dyn Pulse, runtime: &PulseRuntime) -> AccountId {
    let account = NewAccount {
        address: ANNA.into(),
        display_name: Some("Anna".into()),
        provider: ProviderKind::Generic,
        imap: endpoint("imap.pulse.example"),
        smtp: endpoint("smtp.pulse.example"),
        login: None,
        history_days: Some(30),
        sign_in: SignIn::Password(Secret::from(PASSWORD.to_owned())),
    };
    runtime
        .handle()
        .block_on(pulse.add_account(account))
        .unwrap()
}

/// Starts Pulse on `dir`, adds Anna, changes the theme, writes a draft
/// to Ben, and returns the export file.
fn export_from(dir: &Path, server: &Arc<InMemoryMailServer>) -> Vec<u8> {
    let secrets = Arc::new(InMemorySecretStore::new());
    let runtime = PulseRuntime::start(dir, adapters(&secrets, server)).unwrap();
    let pulse = runtime.pulse();
    let anna = add_anna(pulse.as_ref(), &runtime);
    let file = runtime.handle().block_on(async {
        let settings = Settings {
            theme: Theme::Dark,
            ..Settings::default()
        };
        pulse.update_settings(settings).await.unwrap();
        let chat = pulse.start_chat(anna, BEN.into(), None).await.unwrap();
        let draft = Draft {
            conversation_id: chat,
            account_id: anna,
            body_text: DRAFT_TEXT.into(),
            reply_to: None,
            bcc: Vec::new(),
            attachments: Vec::new(),
            updated_at: Timestamp::from_millis(1_000),
            from: None,
            to: None,
            unsigned: false,
        };
        pulse.save_draft(draft).await.unwrap();
        pulse
            .export(Secret::from(PASSPHRASE.to_owned()))
            .await
            .unwrap()
            .bytes
    });
    drop(pulse);
    runtime.shutdown();
    file
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn an_export_restores_into_a_fresh_data_dir() {
    let (old_mac, new_mac) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let server = InMemoryMailServer::new();
    server.add_user(ANNA, &Secret::from(PASSWORD.to_owned()));
    let server = Arc::new(server);
    let file = export_from(old_mac.path(), &server);
    for plain in [DRAFT_TEXT, ANNA, BEN, PASSWORD, "pulse-export"] {
        assert!(!contains(&file, plain), "the export shows {plain:?}");
    }

    // Another Mac: its own keychain and data directory.
    let secrets = Arc::new(InMemorySecretStore::new());
    let runtime = PulseRuntime::start(new_mac.path(), adapters(&secrets, &server)).unwrap();
    let pulse = runtime.pulse();
    runtime.handle().block_on(async {
        let report = pulse
            .import(file, Secret::from(PASSPHRASE.to_owned()))
            .await
            .unwrap();
        assert_eq!((report.accounts, report.drafts), (1, 1));

        let accounts = pulse.accounts().await.unwrap();
        assert_eq!(accounts.len(), 1);
        let anna = accounts[0].account.id;
        assert_eq!(accounts[0].account.address.as_str(), ANNA);
        let secret = secrets.get(&SecretRef::for_account(anna)).await.unwrap();
        assert!(secret.is_none(), "no password travels in an export");
        assert_eq!(pulse.settings().await.unwrap().theme, Theme::Dark);
        let chat = pulse.start_chat(anna, BEN.into(), None).await.unwrap();
        let draft = pulse.draft(chat).await.unwrap().expect("the draft is back");
        assert_eq!(draft.body_text, DRAFT_TEXT);
    });
    drop(pulse);
    runtime.shutdown();
}
