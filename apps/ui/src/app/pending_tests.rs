//! The unsaved draft the client saves when the window closes (plan
//! U45), over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::testing::FakeCore;

use super::composer;
use super::harness::Harness;
use super::tests::{draft_text, open_with_composer, two_chats, type_text};
use crate::i18n::EN;

/// The text of the draft waiting to be saved, if any.
fn pending_text(app: &Harness) -> Option<String> {
    app.env()
        .drafts
        .pending_draft()
        .map(|draft| draft.body_text)
}

#[tokio::test(flavor = "multi_thread")]
async fn typed_text_is_pending_until_saved() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Not saved yet");
    assert_eq!(pending_text(&app).as_deref(), Some("Not saved yet"));
    let drafts = app.env().drafts;
    app.until_core("the autosave", || {
        let saved = drafts.pending_draft().is_none();
        async move { saved }
    })
    .await;
    assert_eq!(
        draft_text(&fake, anna.0).await.as_deref(),
        Some("Not saved yet")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pending_draft_is_flushed() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Typed, then closed");
    // At once, as the window closing within the autosave pause does.
    let flushed = app.env().drafts.flush(&*fake.core).await;
    assert!(flushed.is_ok(), "{flushed:?}");
    assert_eq!(
        draft_text(&fake, anna.0).await.as_deref(),
        Some("Typed, then closed")
    );
    assert_eq!(pending_text(&app), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_leaves_nothing_pending() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Sent before closing");
    let env = app.env();
    app.act(|state| spawn(composer::send(env, anna.0, None, state, &EN)));
    app.until("the sent bubble", |html| {
        html.contains("Sent before closing") && html.contains(EN.status_sending)
    })
    .await;
    assert_eq!(pending_text(&app), None);
    // Closing now must not bring the sent text back as a draft.
    let flushed = app.env().drafts.flush(&*fake.core).await;
    assert!(flushed.is_ok(), "{flushed:?}");
    assert_eq!(draft_text(&fake, anna.0).await, None);
}
