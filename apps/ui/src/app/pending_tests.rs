//! The unsaved draft the client saves when Pulse quits (plan
//! U45), over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::ports::MessageRepo;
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
    // At once, as quitting within the autosave pause does.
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
    // Closing now must not bring the sent text back as a draft.
    let flushed = app.env().drafts.flush(&*fake.core).await;
    assert!(flushed.is_ok(), "{flushed:?}");
    assert_eq!(draft_text(&fake, anna.0).await, None);
    assert_eq!(pending_text(&app), None);
}

/// A reply from a notification did not go out while its chat was open. An
/// autosave that waited for its turn must not write over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_put_back_into_an_open_chat_is_not_written_over() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Typed");
    let env = app.env();
    let now = env.clock.now();
    let added = env
        .drafts
        .append(&*fake.core, anna.0, "Reply".into(), now)
        .await;
    assert!(added.is_ok());
    // First in line, before the composer reads the draft again.
    app.act(|state| spawn(composer::save_now(env, anna, state, None)));
    app.until_state("both texts", |state| {
        state.composer.peek().text == "Typed\n\nReply"
    })
    .await;
    let stored = draft_text(&fake, anna.0).await;
    assert_eq!(stored.as_deref(), Some("Typed\n\nReply"));
    // From now on it is saved again.
    type_text(&app, anna, "Typed more");
    app.until_core("the new text", || async {
        draft_text(&fake, anna.0).await.as_deref() == Some("Typed more")
    })
    .await;
}

/// The same with a send that waited for its turn: the user has not seen the
/// whole draft, and what they typed would stay in it, to be sent twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_that_grew_unseen_is_not_sent() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Typed");
    let env = app.env();
    let now = env.clock.now();
    let added = env
        .drafts
        .append(&*fake.core, anna.0, "Reply".into(), now)
        .await;
    assert!(added.is_ok());
    // An edit would be lost, so it is refused too.
    type_text(&app, anna, "Typed late");
    app.act(|state| spawn(composer::send(env, anna.0, None, state, &EN)));
    app.until_state("both texts", |state| {
        state.composer.peek().text == "Typed\n\nReply"
    })
    .await;
    let page = fake.world.store.messages_page(anna.0, None, 10).await;
    assert_eq!(page.map(|page| page.len()).ok(), Some(1));
}
