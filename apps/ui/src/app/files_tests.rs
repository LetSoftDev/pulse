//! A file card's *Open* over the fake core and a recording platform.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::{chats, files};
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

fn app_opened(app: &Harness) -> Vec<(String, Vec<u8>)> {
    app.opened
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}
