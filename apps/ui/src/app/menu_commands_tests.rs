//! The menu bar's commands and the number on the icon, over `FakeCore`.

use std::sync::PoisonError;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::chat_actions::{DeleteTarget, ask_delete};
use super::env::MenuCommand;
use super::harness::Harness;
use super::state::{AppState, Pane};
use super::tests::two_chats;
use super::{chat_actions, chats};
use crate::i18n::EN;

/// Chooses `command` in the menu bar; whether anyone was there to run it.
fn choose(app: &Harness, command: MenuCommand) -> bool {
    app.env().platform.menu_commands.send(command).is_ok()
}

fn is_new_chat(state: AppState) -> bool {
    matches!(*state.pane.peek(), Pane::NewChat { .. })
}

async fn with_chats(fake: &FakeCore) -> Harness {
    let mut app = Harness::running(fake, true);
    app.until("both chats", |html| {
        html.contains("anna@pulse.example") && html.contains("boris@pulse.example")
    })
    .await;
    app
}

#[tokio::test(flavor = "multi_thread")]
async fn search_goes_to_the_open_chat_and_else_to_all_of_them() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = with_chats(&fake).await;
    choose(&app, MenuCommand::Search);
    app.until_state("the list's field", |state| *state.search_focus.peek() == 1)
        .await;

    app.act(|state| chats::open(state, anna));
    choose(&app, MenuCommand::Search);
    app.until("the chat's field", |html| html.contains(EN.search_in_chat))
        .await;
    choose(&app, MenuCommand::Search);
    app.until_state("the focus back in it", |state| {
        *state.chat_search_focus.peek() == 1 && *state.search_focus.peek() == 1
    })
    .await;
    choose(&app, MenuCommand::SearchAll);
    app.until_state("the list's field again", |state| {
        *state.search_focus.peek() == 2
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_chat_opens_from_anywhere_but_not_behind_a_question() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = with_chats(&fake).await;
    app.act(|state| {
        chats::open(state, anna);
        ask_delete(state, DeleteTarget::Chat(anna));
    });
    choose(&app, MenuCommand::NewChat);
    app.run_for(Duration::from_millis(100)).await;
    app.act(|state| {
        assert!(!is_new_chat(state));
        chat_actions::cancel_delete(state);
    });
    choose(&app, MenuCommand::NewChat);
    app.until_state("the new chat", is_new_chat).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_an_account_there_is_nobody_to_run_a_command() {
    let fake = FakeCore::empty();
    let mut app = Harness::running(&fake, true);
    app.until("Welcome", |html| html.contains(EN.connect_email))
        .await;
    assert!(!choose(&app, MenuCommand::NewChat));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_icon_shows_the_unread_messages_of_the_chats() {
    let fake = FakeCore::new().await;
    let ((anna, _), boris) = two_chats(&fake).await;
    let core = fake.core.clone();
    let mut app = with_chats(&fake).await;
    app.until_state("both counted", |state| *state.unread.peek() == 2)
        .await;
    core.set_muted(anna, true).await.unwrap();
    app.until_state("the muted one not", |state| *state.unread.peek() == 1)
        .await;
    core.mark_read(boris).await.unwrap();
    app.until_state("none left", |state| *state.unread.peek() == 0)
        .await;
    let shown = app
        .badges
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(shown, [2, 1, 0]);
}
