//! Deleting all local data from Settings (plan U34), over a recording
//! platform.

use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use dioxus::prelude::*;

use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::state::{AppState, Pane};
use super::wipe;
use crate::i18n::EN;

/// The app over `fake` with Settings open.
async fn settings_open(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("the chat list", |html| html.contains(EN.no_chats))
        .await;
    app.act(|state: AppState| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.until("settings", |html| html.contains(EN.wipe_open))
        .await;
    app
}

#[tokio::test(flavor = "multi_thread")]
async fn wipe_asks_then_calls_the_platform() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    app.act(wipe::ask);
    let html = app
        .until("the question", |html| html.contains(EN.wipe_title))
        .await;
    assert!(html.contains(EN.wipe_warning), "{html}");
    assert!(
        html.contains(r#"class="app-content" inert="true""#),
        "nothing else can be reached: {html}"
    );
    assert_eq!(app.wipes.counts(), (0, 0), "nothing before the answer");
    app.act(wipe::cancel);
    let html = app
        .until("the question closed", |html| !html.contains(EN.wipe_title))
        .await;
    assert!(!html.contains("inert"), "{html}");
    assert_eq!(app.wipes.counts(), (0, 0));
    app.act(wipe::ask);
    app.until("the question again", |html| html.contains(EN.wipe_title))
        .await;
    let platform = app.env().platform;
    app.act(|state| wipe::confirm(&platform, state));
    let wipes = app.wipes.clone();
    app.until_core("the wipe and the quit", || {
        let counts = wipes.counts();
        async move { counts == (1, 1) }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keychain_leftovers_are_shown_before_quitting() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    app.wipes.keychain_left.store(2, Ordering::SeqCst);
    app.act(wipe::ask);
    app.until("the question", |html| html.contains(EN.wipe_title))
        .await;
    let platform = app.env().platform;
    app.act(|state| wipe::confirm(&platform, state));
    let left = (EN.wipe_keychain_left)(2);
    let html = app
        .until("what was left", |html| html.contains(&left))
        .await;
    assert!(html.contains(EN.wipe_done_title), "{html}");
    assert!(html.contains(EN.quit), "{html}");
    assert_eq!(app.wipes.counts(), (1, 0), "the user reads it first");
    let badges = app.badges.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(badges.last(), Some(&0), "no number of deleted mail stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_keychain_left_are_both_shown() {
    let fake = FakeCore::new().await;
    let mut app = settings_open(&fake).await;
    app.wipes.keychain_left.store(2, Ordering::SeqCst);
    app.wipes.files_left.store(true, Ordering::SeqCst);
    app.act(wipe::ask);
    app.until("the question", |html| html.contains(EN.wipe_title))
        .await;
    let platform = app.env().platform;
    app.act(|state| wipe::confirm(&platform, state));
    let html = app
        .until("what was left", |html| html.contains(EN.wipe_failed_title))
        .await;
    assert!(html.contains(EN.wipe_failed_text), "{html}");
    assert!(html.contains(&(EN.wipe_keychain_left)(2)), "{html}");
    assert_eq!(app.wipes.counts(), (1, 0), "the user reads it first");
}
