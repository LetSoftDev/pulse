//! The *Chat* menu and its keys, over `FakeCore`.

use std::time::Duration;

use dioxus::prelude::{ReadableExt as _, WritableExt as _};
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::chat_actions::{self, DeleteTarget, ask_delete};
use super::env::MenuCommand;
use super::harness::Harness;
use super::state::Pane;
use super::tests::two_chats;
use super::{chats, new_chat, original, row_menu, search};
use crate::components::MenuPoint;
use crate::view::neighbour::Step;

const NEXT: MenuCommand = MenuCommand::OpenNeighbour(Step::Next);
const PREVIOUS: MenuCommand = MenuCommand::OpenNeighbour(Step::Previous);

/// The app with Boris's chat above Anna's; none is open.
async fn boris_above_anna(fake: &FakeCore) -> (Harness, ConversationId, ConversationId) {
    let ((anna, _), boris) = two_chats(fake).await;
    let mut app = Harness::running(fake, true);
    app.until("both chats", |html| {
        html.contains("anna@pulse.example") && html.contains("boris@pulse.example")
    })
    .await;
    (app, boris, anna)
}

fn choose(app: &Harness, command: MenuCommand) {
    let sent = app.env().platform.menu_commands.send(command);
    sent.unwrap_or_else(|error| panic!("nobody runs {error:?}"));
}

async fn until_open(app: &mut Harness, chat: ConversationId) {
    app.until_state("the chat", |state| state.open_conversation() == Some(chat))
        .await;
}

/// Chooses `command`, which must leave `chat` open.
async fn stays_at(app: &mut Harness, command: MenuCommand, chat: ConversationId) {
    choose(app, command);
    app.run_for(Duration::from_millis(100)).await;
    assert_eq!(app.act(|state| state.open_conversation()), Some(chat));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_keys_go_through_the_list_and_stop_at_its_ends() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    choose(&app, NEXT);
    until_open(&mut app, boris).await;
    stays_at(&mut app, PREVIOUS, boris).await;
    choose(&app, NEXT);
    until_open(&mut app, anna).await;
    stays_at(&mut app, NEXT, anna).await;
    choose(&app, PREVIOUS);
    until_open(&mut app, boris).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_archived_chat_stays_open_and_the_next_one_follows_it() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    let archived = async || fake.core.chat(boris).await.is_ok_and(|chat| chat.archived);
    app.act(|state| chats::open(state, boris));
    app.run_for(Duration::from_millis(100)).await;

    choose(&app, MenuCommand::Archive);
    app.until_core("in the archive", &archived).await;
    app.until("the list without it", |html| {
        html.matches("class=\"chat-row\"").count() == 1
    })
    .await;
    assert_eq!(app.act(|state| state.open_conversation()), Some(boris));

    choose(&app, MenuCommand::Archive);
    app.until_core("back from it", async || !archived().await)
        .await;
    app.until("both again", |html| {
        html.matches("class=\"chat-row\"").count() == 2
    })
    .await;

    choose(&app, MenuCommand::Archive);
    app.until("the list without it", |html| {
        html.matches("class=\"chat-row\"").count() == 1
    })
    .await;
    choose(&app, NEXT);
    until_open(&mut app, anna).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_marked_unread_closes_and_the_next_one_follows_it() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    let unread = async || {
        let chat = fake.core.chat(boris).await;
        chat.is_ok_and(|chat| chat.unread_count > 0)
    };
    app.act(|state| chats::open(state, boris));
    app.until_core("read, since it is open", async || !unread().await)
        .await;

    choose(&app, MenuCommand::MarkRead);
    app.until_state("closed", |state| *state.pane.peek() == Pane::Empty)
        .await;
    assert!(unread().await);

    choose(&app, NEXT);
    until_open(&mut app, anna).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reply_goes_to_the_message_field_of_the_open_chat() {
    let fake = FakeCore::new().await;
    let (mut app, boris, _) = boris_above_anna(&fake).await;
    choose(&app, MenuCommand::Reply);
    app.run_for(Duration::from_millis(100)).await;
    assert_eq!(app.act(|state| *state.composer_focus.peek()), 0);

    let page = fake.core.conversation_page(boris, None, 1).await;
    let message = page.unwrap_or_else(|error| panic!("{error:?}"))[0]
        .message
        .id;
    app.act(|state| {
        chats::open(state, boris);
        original::show(state, message);
    });
    choose(&app, MenuCommand::Reply);
    app.until_state("the focus in the field", |state| {
        *state.composer_focus.peek() == 1 && state.original.peek().is_none()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_changes_behind_a_question() {
    let fake = FakeCore::new().await;
    let (mut app, boris, _) = boris_above_anna(&fake).await;
    app.act(|state| {
        chats::open(state, boris);
        ask_delete(state, DeleteTarget::Chat(boris));
    });
    for command in [
        NEXT,
        PREVIOUS,
        MenuCommand::Reply,
        MenuCommand::Archive,
        MenuCommand::MarkRead,
        MenuCommand::Settings,
    ] {
        stays_at(&mut app, command, boris).await;
    }
    let chat = fake.core.chat(boris).await;
    assert!(chat.is_ok_and(|chat| !chat.archived));
    assert_eq!(app.act(|state| *state.composer_focus.peek()), 0);

    app.act(chat_actions::cancel_delete);
    choose(&app, MenuCommand::Settings);
    app.until_state("the settings", |state| *state.pane.peek() == Pane::Settings)
        .await;
}

/// The results of a search are another list, also where they share chats
/// with the last one.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_starts_at_its_top_once_its_results_are_there() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    let clara = fake
        .seed_incoming("m3@pulse.example", "clara@pulse.example", "Hello", 3_000)
        .await;
    app.until("her chat", |html| html.contains("clara@pulse.example"))
        .await;
    app.act(|state| chats::open(state, clara));
    app.run_for(Duration::from_millis(100)).await;

    // The list on screen is still the last one, where Boris is next.
    app.act(|state| search::set_text(state, "Hi from".to_owned()));
    stays_at(&mut app, NEXT, clara).await;
    app.until("the results", |html| !html.contains("Hello</span>"))
        .await;
    choose(&app, NEXT);
    until_open(&mut app, boris).await;
    assert!(app.act(|state| state.highlight.peek().is_some()));
    choose(&app, NEXT);
    until_open(&mut app, anna).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_opened_from_elsewhere_does_not_go_on_from_the_last_one() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    let clara = fake
        .seed_incoming("m3@pulse.example", "clara@pulse.example", "Hello", 500)
        .await;
    fake.core
        .archive(clara)
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));
    app.act(|state| chats::open(state, anna));
    app.run_for(Duration::from_millis(100)).await;
    // From a notification, say: her chat is not in the list.
    app.act(|state| chats::open(state, clara));
    app.run_for(Duration::from_millis(100)).await;
    choose(&app, NEXT);
    until_open(&mut app, boris).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_typed_into_a_form_is_kept() {
    let fake = FakeCore::new().await;
    let (mut app, ..) = boris_above_anna(&fake).await;
    app.act(|state| new_chat::open(state, "clara@pulse.example".to_owned()));
    for command in [NEXT, MenuCommand::Settings] {
        choose(&app, command);
        app.run_for(Duration::from_millis(100)).await;
        assert!(app.act(|state| matches!(*state.pane.peek(), Pane::NewChat(_))));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_only_closes_the_menu_of_another_chat() {
    let fake = FakeCore::new().await;
    let (mut app, boris, anna) = boris_above_anna(&fake).await;
    app.act(|state| {
        chats::open(state, boris);
        row_menu::open(state, anna, MenuPoint { x: 1.0, y: 1.0 });
    });
    stays_at(&mut app, MenuCommand::Archive, boris).await;
    assert!(app.act(|state| state.row_menu.peek().is_none()));
    for chat in [boris, anna] {
        let chat = fake.core.chat(chat).await;
        assert!(chat.is_ok_and(|chat| !chat.archived));
    }
}

/// The dialog of the user's own accent belongs to Settings, and goes with it.
#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_of_an_own_accent_is_a_question_too() {
    let fake = FakeCore::new().await;
    let (mut app, boris, _) = boris_above_anna(&fake).await;
    choose(&app, MenuCommand::Settings);
    app.until("the settings", |html| html.contains("settings-appearance"))
        .await;
    app.act(|state| {
        let mut picking = state.picking_accent;
        picking.set(true);
    });
    app.until("the dialog", |html| html.contains("aria-modal"))
        .await;
    choose(&app, NEXT);
    app.run_for(Duration::from_millis(100)).await;
    assert!(app.act(|state| *state.pane.peek() == Pane::Settings));

    // A clicked notification.
    app.act(|state| chats::open(state, boris));
    app.until_state("no dialog", |state| !*state.picking_accent.peek())
        .await;
}
