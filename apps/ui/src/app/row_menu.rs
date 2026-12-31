//! The chat menu a right click opens on a row of the chat list.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::facade::Pulse;
use pulse_core::model::Direction;
use pulse_core::views::ChatListItem;

use super::chat_actions::{ask_delete_chat, chat_handler};
use super::env::AppEnv;
use super::state::AppState;
use crate::components::{ChatContextMenu, MenuPoint};
use crate::context::use_strings;
use crate::view::chat_menu::{ChatAction, chat_actions};
use crate::view::chat_rows::title_of;
use crate::view::pages::PAGE_SIZE;

/// The open menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowMenu {
    /// The chat it is for.
    pub chat: ConversationId,
    /// Where the click was.
    pub at: MenuPoint,
}

/// Opens the menu of `chat` at `at`, with a fresh line above the list.
pub fn open(state: AppState, chat: ConversationId, at: MenuPoint) {
    let (mut menu, mut notice) = (state.row_menu, state.list_notice);
    notice.set(None);
    menu.set(Some(RowMenu { chat, at }));
}

/// Closes the menu.
pub fn close(state: AppState) {
    let mut menu = state.row_menu;
    menu.set(None);
}

/// The menu, while one is open. It shows once the chat's actions are read
/// from the core, and not at all if the chat is gone.
#[component]
pub fn RowMenuContainer() -> Element {
    let state = use_context::<AppState>();
    let Some(menu) = (state.row_menu)() else {
        return rsx! {};
    };
    rsx! {
        OpenRowMenu { key: "{menu.chat}", menu }
    }
}

#[component]
fn OpenRowMenu(menu: RowMenu) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let pulse = env.pulse.clone();
    let loaded = use_resource(move || load(pulse.clone(), menu.chat));
    let Some(Some((chat, actions))) = loaded.read().clone() else {
        return rsx! {};
    };
    let run = chat_handler(&env, state, menu.chat, s);
    rsx! {
        ChatContextMenu {
            actions,
            at: menu.at,
            onaction: move |action| match action {
                // The chat may not be the open one: the question names it.
                ChatAction::Delete => ask_delete_chat(state, &chat, title_of(&chat, &state.book.peek())),
                _ => run.call(action),
            },
            onclose: move |()| close(state),
        }
    }
}

/// The chat and what its menu offers: the same as the menu in the
/// open conversation. `None` if the chat is gone.
pub(super) async fn load(
    pulse: Arc<dyn Pulse>,
    chat: ConversationId,
) -> Option<(ChatListItem, Vec<ChatAction>)> {
    let item = pulse.chat(chat).await.ok()?;
    let newest = pulse.conversation_page(chat, None, PAGE_SIZE).await.ok()?;
    let has_incoming = newest
        .iter()
        .any(|view| view.message.direction == Direction::Incoming);
    let actions = chat_actions(&item, has_incoming);
    Some((item, actions))
}
