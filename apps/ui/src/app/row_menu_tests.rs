//! The menu a right click opens on a chat-list row, over `FakeCore`.

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::testing::FakeCore;

use super::chat_actions::{self, DeleteTarget};
use super::chat_actions_tests::list_of;
use super::harness::Harness;
use super::row_menu;
use super::state::Pane;
use super::tests::{open_with_composer, two_chats};
use crate::components::MenuPoint;
use crate::i18n::EN;

const AT: MenuPoint = MenuPoint { x: 120.0, y: 300.0 };
const MENU: &str = "context-menu";

/// The menu's HTML.
fn menu_of(html: &str) -> &str {
    html.split(MENU).nth(1).unwrap_or_default()
}

/// It offers what the chat's own menu does, marks its row, and neither
/// opens the chat nor reads it.
#[tokio::test(flavor = "multi_thread")]
async fn a_right_click_opens_the_chats_menu_and_leaves_the_chat_alone() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| html.contains("boris@pulse.example"))
        .await;

    app.act(|state| row_menu::open(state, anna, AT));
    let html = app.until("the menu", |html| html.contains(MENU)).await;

    let menu = menu_of(&html);
    assert!(
        menu.contains("--menu-x: 120px; --menu-y: 300px; --menu-items: 10"),
        "{menu}"
    );
    for item in [
        EN.mark_read,
        EN.pin,
        EN.mute,
        EN.archive,
        EN.move_to_other,
        EN.move_to_newsletters,
        EN.join_with,
        EN.delete_chat,
    ] {
        assert!(menu.contains(&format!(">{item}<")), "{item}: {menu}");
    }
    let marked: Vec<&str> = html.split(r#"data-menu-open="true""#).skip(1).collect();
    assert_eq!(marked.len(), 1, "{html}");
    assert!(marked[0].contains("anna@pulse.example"), "{html}");
    app.act(|state| assert!(*state.pane.peek() == Pane::Empty));
    assert_eq!(fake.core.chat(anna).await.unwrap().unread_count, 1);

    app.act(row_menu::close);
    app.until("the menu gone", |html| !html.contains(MENU))
        .await;
}

/// *Mark as unread* for a chat that was read, like in its own menu.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_chat_can_be_marked_unread_from_the_list() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    fake.core.mark_read(anna).await.unwrap();
    let mut app = Harness::running(&fake, true);
    app.until("both chats", |html| html.contains("boris@pulse.example"))
        .await;
    app.act(|state| row_menu::open(state, anna, AT));
    let html = app.until("the menu", |html| html.contains(MENU)).await;
    assert!(menu_of(&html).contains(EN.mark_unread), "{html}");
}

/// Another chat is open: the question names the one it is about, and the
/// refusal (no Trash here) shows above the list, not in the open chat.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_from_the_list_names_the_chat_and_reports_above_the_list() {
    let fake = FakeCore::new().await;
    let ((anna, _), boris) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    open_with_composer(&mut app, boris).await;

    let chat = fake.core.chat(anna).await.unwrap();
    app.act(|state| chat_actions::ask_delete_chat(state, &chat, Some("Anna".into())));
    let html = app
        .until("the question", |html| html.contains("alertdialog"))
        .await;
    assert!(html.contains(&(EN.delete_chat_named)("Anna")), "{html}");

    let env = app.env();
    app.act(|state| chat_actions::confirm_delete(&env, state, &EN));
    let html = app
        .until("the reason", |html| html.contains(EN.delete_chat_refused))
        .await;
    assert!(list_of(&html).contains(EN.delete_chat_refused), "{html}");
    app.act(|state| {
        assert!(state.notice.peek().is_none());
        assert_eq!(state.open_conversation(), Some(boris));
        // The next menu starts with a fresh line.
        row_menu::open(state, anna, AT);
        assert!(state.list_notice.peek().is_none());
    });
}

/// The question can be asked with no chat open at all.
#[tokio::test(flavor = "multi_thread")]
async fn the_delete_question_shows_with_no_chat_open() {
    let fake = FakeCore::new().await;
    let ((anna, _), _) = two_chats(&fake).await;
    let mut app = Harness::running(&fake, true);
    app.act(|state| chat_actions::ask_delete(state, DeleteTarget::Chat(anna)));
    app.until("the question", |html| html.contains("alertdialog"))
        .await;
}
