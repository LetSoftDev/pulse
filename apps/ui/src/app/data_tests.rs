//! Export from Settings and import on the welcome screen, over
//! `FakeCore` and its fake export codec (plan U26–U29).

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::Secret;
use pulse_core::facade::Pulse;
use pulse_core::ports::ArchiveCodec;
use pulse_core::testing::{FakeCore, WorkerCall};

use super::data;
use super::harness::Harness;
use super::state::{AppState, Pane};
use crate::i18n::EN;
use crate::view::export::{ExportForm, ImportForm, PassphraseProblem};

const PASSPHRASE: &str = "correct horse";

/// The app over `fake` with Settings open.
async fn settings_open(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat list", |html| html.contains(EN.no_chats))
        .await;
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("settings", |html| html.contains(EN.your_data))
        .await;
    app
}

/// An export form with `passphrase` typed, and `again`.
fn typed(app: &Harness, passphrase: &str, again: &str) -> Signal<ExportForm> {
    let form = ExportForm {
        open: true,
        passphrase: passphrase.into(),
        again: again.into(),
        ..ExportForm::default()
    };
    app.act(|_| Signal::new(form))
}

/// An import form with `passphrase` typed.
fn import_typed(app: &Harness, passphrase: &str) -> Signal<ImportForm> {
    let form = ImportForm {
        open: true,
        passphrase: passphrase.into(),
        ..ImportForm::default()
    };
    app.act(|_| Signal::new(form))
}

#[tokio::test(flavor = "multi_thread")]
async fn export_saves_an_encrypted_file_to_downloads() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    let form = typed(&app, PASSPHRASE, PASSPHRASE);
    let env = app.env();
    app.act(|_| spawn(data::export(env, form, &EN)));
    app.until_state("the export saved", |_| form.peek().saved.is_some())
        .await;
    let saved = app
        .saved
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let [(name, bytes)] = saved.as_slice() else {
        panic!("one file: {saved:?}");
    };
    assert!(
        name.starts_with("Pulse export ") && name.ends_with(".pulse"),
        "{name}"
    );
    let archive = fake
        .archives
        .open(bytes.clone(), Secret::from(PASSPHRASE.to_owned()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(archive.accounts.len(), 1);
    let after = form.peek().clone();
    assert_eq!(after.saved, Some((EN.saved_to)(name)));
    assert!(after.passphrase.is_empty() && after.again.is_empty());
    assert!(!after.open && !after.busy && after.error.is_none());
}

/// The user counts on the file as the copy of the key.
#[tokio::test(flavor = "multi_thread")]
async fn an_export_without_the_key_says_so() {
    let fake = FakeCore::new().await;
    let account = fake.world.account.id;
    let enabled = fake.core.enable_encryption(account).await;
    let lost = fake.world.keys.forget(account).await;
    assert!(enabled.is_ok() && lost.is_ok());
    let mut app = settings_open(&fake).await;
    let form = typed(&app, PASSPHRASE, PASSPHRASE);
    let env = app.env();
    app.act(|_| spawn(data::export(env, form, &EN)));
    app.until_state("the export saved", |_| form.peek().saved.is_some())
        .await;
    let error = form.peek().error.clone();
    assert_eq!(error.as_deref(), Some(EN.export_key_missing));
}

#[tokio::test(flavor = "multi_thread")]
async fn passphrases_that_differ_or_are_short_export_nothing() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    for (first, second, problem) in [
        (PASSPHRASE, "correct horsE", PassphraseProblem::Different),
        ("seven77", "seven77", PassphraseProblem::TooShort),
    ] {
        let form = typed(&app, first, second);
        let env = app.env();
        app.act(|_| spawn(data::export(env, form, &EN)));
        app.until_state("the problem shown", |_| {
            form.peek().problem == Some(problem)
        })
        .await;
        let after = form.peek().clone();
        assert!(after.passphrase.is_empty() && after.again.is_empty());
    }
    assert!(fake.archives.sealed().is_empty());
    assert!(
        app.saved
            .lock()
            .map(|saved| saved.is_empty())
            .unwrap_or(false)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn import_from_welcome_restores_accounts() {
    let source = FakeCore::new().await;
    let file = source
        .core
        .export(Secret::from(PASSPHRASE.to_owned()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"))
        .bytes;
    let fake = FakeCore::empty_with_archives(Arc::clone(&source.archives));
    let mut app = Harness::running(&fake, true);
    app.until("welcome", |html| html.contains(EN.import_open))
        .await;
    let form = import_typed(&app, PASSPHRASE);
    let core: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| spawn(data::import(core, state, form, file, &EN)));
    app.until("the chat list", |html| html.contains(EN.no_chats))
        .await;
    let accounts = fake
        .core
        .accounts()
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].account.address, source.world.account.address);
    // The imported account starts and, with no secret, asks to sign in.
    assert!(
        fake.workers
            .calls()
            .contains(&WorkerCall::Start(accounts[0].account.id))
    );
    assert!(form.peek().passphrase.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_passphrase_says_so() {
    let source = FakeCore::new().await;
    let file = source
        .core
        .export(Secret::from(PASSPHRASE.to_owned()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"))
        .bytes;
    let fake = FakeCore::empty_with_archives(Arc::clone(&source.archives));
    let mut app = Harness::running(&fake, true);
    app.until("welcome", |html| html.contains(EN.import_open))
        .await;
    let form = import_typed(&app, "battery staple");
    let core: Arc<dyn Pulse> = fake.core.clone();
    app.act(|state| spawn(data::import(core, state, form, file, &EN)));
    app.until_state("the error", |_| form.peek().error.is_some())
        .await;
    let after = form.peek().clone();
    assert_eq!(
        after.error.as_deref(),
        Some(EN.export_error_wrong_passphrase)
    );
    assert!(after.passphrase.is_empty() && !after.busy);
    assert!(fake.core.accounts().await.is_ok_and(|a| a.is_empty()));
    let html = app
        .until("still welcome", |html| html.contains(EN.connect_email))
        .await;
    assert!(html.contains(EN.import_open), "{html}");
}
