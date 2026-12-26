//! Clicks on system notifications, over `FakeCore`.

use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::testing::FakeCore;

use super::harness::Harness;
use super::state::Pane;
use super::tests::{draft_text, open_with_composer, two_chats, type_text};
use super::{AppState, removal, wipe};
use crate::i18n::EN;

fn shows(state: AppState, id: ConversationId) -> bool {
    *state.pane.peek() == Pane::Conversation(id)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_opens_the_conversation_from_anywhere() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
    });
    app.click_notice(boris);
    app.until_state("Boris", |state| shows(state, boris)).await;
    app.click_notice(anna.0);
    app.until_state("Anna", |state| shows(state, anna.0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_click_that_started_pulse_opens_its_conversation() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::started_by_notice(&fake, anna.0);
    app.until_state("Anna", |state| shows(state, anna.0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_click_on_the_same_notice_opens_it_again() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.click_notice(anna.0);
    app.until_state("Anna", |state| shows(state, anna.0)).await;
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::People);
    });
    app.click_notice(anna.0);
    app.until_state("Anna again", |state| shows(state, anna.0))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_keeps_the_text_typed_in_the_other_chat() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    type_text(&app, anna, "Half a thought");
    app.click_notice(boris);
    app.until_state("Boris", |state| shows(state, boris)).await;
    app.until_core("Anna's draft", || async {
        draft_text(&fake, anna.0).await.as_deref() == Some("Half a thought")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_leads_nowhere_changes_nothing() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.click_notice(anna.0);
    app.until_state("Anna", |state| shows(state, anna.0)).await;
    // A chat that is gone, then the notice about several chats.
    app.click_notice(ConversationId::new());
    app.run_for(Duration::from_millis(200)).await;
    app.click_notice(None);
    app.run_for(Duration::from_millis(100)).await;
    assert!(app.act(|state| shows(state, anna.0)));
    // The next click still works.
    app.click_notice(boris);
    app.until_state("Boris", |state| shows(state, boris)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_closes_the_question_before_removing_an_account() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    let core = fake.core.clone();
    app.act(|state| {
        let mut pane = state.pane;
        pane.set(Pane::Settings);
        removal::ask(core, state, anna.1, ("me@pulse.example".into(), false), &EN);
    });
    app.until_state("the question", |state| {
        state.removal_question.peek().is_some()
    })
    .await;
    app.click_notice(anna.0);
    app.until_state("Anna", |state| shows(state, anna.0)).await;
    // Else it would greet the next visit to Settings, unasked.
    assert!(app.act(|state| state.removal_question.peek().is_none()));
}

/// Its *Open the lock* would be about a chat no longer on the screen.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_closes_the_question_before_a_lock_opens() {
    let fake = FakeCore::new().await;
    let (anna, boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, anna.0).await;
    app.act(|state| {
        let mut unlocking = state.unlocking;
        unlocking.set(Some(anna.0));
    });
    app.click_notice(boris);
    app.until_state("Boris", |state| shows(state, boris)).await;
    assert!(app.act(|state| state.unlocking.peek().is_none()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_does_nothing_while_the_wipe_dialog_is_open() {
    let fake = FakeCore::new().await;
    let (anna, _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(wipe::ask);
    app.click_notice(anna.0);
    app.run_for(Duration::from_millis(200)).await;
    assert!(app.act(|state| *state.pane.peek() == Pane::Empty));
}
