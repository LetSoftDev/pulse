//! A file card's *Open* over the fake core and a recording platform.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::AutoLock;
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::state::{AppState, Pane};
use super::{chats, files};
use crate::components::{FileRequest, FileState};
use crate::i18n::EN;

fn pulse(fake: &FakeCore) -> Arc<dyn Pulse> {
    fake.core.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn open_hands_the_bytes_to_the_platform() {
    let fake = FakeCore::new().await;
    let (id, file) = fake
        .seed_with_attachment("f1@pulse.example", b"%PDF-1.7")
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    let html = app
        .until("the conversation", |html| html.contains("plan.pdf"))
        .await;
    assert!(html.contains(r#"aria-label="Open plan.pdf""#), "{html}");
    let (core, open) = (pulse(&fake), app.env().platform.open_file);
    app.act(|state| {
        spawn(files::open_attachment(
            core,
            open,
            file,
            "plan.pdf".into(),
            state,
            &EN,
        ))
    });
    let opened = app.opened.clone();
    app.until_state("the file opened", |state| {
        state.files.peek().is_empty() && opened.lock().is_ok_and(|files| !files.is_empty())
    })
    .await;
    assert_eq!(
        app_opened(&app),
        [("plan.pdf".to_owned(), b"%PDF-1.7".to_vec())]
    );
    assert!(app.saved.lock().is_ok_and(|saved| saved.is_empty()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_outside_the_allow_list_is_never_opened() {
    let fake = FakeCore::new().await;
    let (id, file) = fake
        .seed_with_attachment("f1@pulse.example", b"#!/bin/sh")
        .await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chats::open(state, id));
    app.until("the conversation", |html| html.contains("plan.pdf"))
        .await;
    let (core, open) = (pulse(&fake), app.env().platform.open_file);
    app.act(|state| {
        spawn(files::open_attachment(
            core,
            open,
            file,
            "run.command".into(),
            state,
            &EN,
        ))
    });
    app.run_for(std::time::Duration::from_millis(200)).await;
    assert!(app_opened(&app).is_empty());
}

/// The user asked for it before the lock closed; it would show over it.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_opens_in_another_app_once_pulse_is_locked() {
    let fake = FakeCore::new().await;
    let (_, file) = fake
        .seed_with_attachment("f1@pulse.example", b"%PDF-1.7")
        .await;
    fake.set_auto_lock(AutoLock::Hour).await;
    let mut app = Harness::running(&fake, true);
    let (core, open) = (pulse(&fake), app.env().platform.open_file);
    fake.core.lock_app().await.unwrap();
    app.act(|state| {
        let name = "plan.pdf".to_owned();
        spawn(files::open_attachment(core, open, file, name, state, &EN))
    });
    app.run_for(std::time::Duration::from_millis(200)).await;
    assert!(app_opened(&app).is_empty());
    app.act(|state| assert!(state.files.peek().is_empty(), "the card is as before"));
}

/// A download goes on when the user leaves the pane it was started in; its
/// card would say *Saving…* for ever otherwise.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_outlives_its_pane() {
    let fake = FakeCore::new().await;
    let (chat, file) = fake
        .seed_with_attachment("f1@pulse.example", b"%PDF-1.7")
        .await;
    let mut app = Harness::running(&fake, true);
    let show = |pane: Pane| {
        move |state: AppState| {
            let mut shown = state.pane;
            shown.set(pane);
        }
    };
    app.act(show(Pane::Files));
    app.until("the file", |html| html.contains("person-files"))
        .await;
    let (finish, finished) = tokio::sync::watch::channel(false);
    let mut env = app.env();
    env.platform.save_download = Arc::new(move |name, _| {
        let mut finished = finished.clone();
        Box::pin(async move {
            let _ = finished.wait_for(|done| *done).await;
            Ok(name)
        })
    });
    app.act_in("FilesContainer", |state| {
        let name_of = |_| Some("plan.pdf".to_owned());
        files::handler(&env, state, name_of, &EN).call(FileRequest::Download(file));
    });
    let is = move |expected: FileState| {
        move |state: AppState| state.files.peek().get(&file) == Some(&expected)
    };
    app.until_state("the download running", is(FileState::Working))
        .await;
    app.act(show(Pane::Settings));
    app.run_for(std::time::Duration::from_millis(50)).await;
    app.act(|state| chats::open(state, chat));
    assert!(app.act(is(FileState::Working)), "still running");
    finish.send_replace(true);
    app.until_state("the file saved", is(FileState::Saved))
        .await;
}

fn app_opened(app: &Harness) -> Vec<(String, Vec<u8>)> {
    app.opened
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}
