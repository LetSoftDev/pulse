//! The chat menu (plan U39): behind *More* in the conversation header,
//! and at the pointer after a right click on a chat-list row.

use dioxus::prelude::*;

use super::menu::{ContextMenu, Menu, MenuItem, MenuPoint};
use crate::context::use_strings;
use crate::view::chat_menu::ChatAction;

/// *More* in the conversation header: archive or unarchive, move to
/// another category, sort automatically, delete. `open` makes it start
/// open (the preview gallery).
#[component]
pub fn ChatMenu(
    actions: Vec<ChatAction>,
    #[props(default)] open: bool,
    onaction: EventHandler<ChatAction>,
) -> Element {
    let s = use_strings();
    rsx! {
        Menu { label: s.chat_actions, class: "chat-menu", open,
            ChatMenuItems { actions, onaction }
        }
    }
}

/// The same menu at the pointer, for the chat a right click was on.
#[component]
pub fn ChatContextMenu(
    actions: Vec<ChatAction>,
    at: MenuPoint,
    onaction: EventHandler<ChatAction>,
    onclose: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        ContextMenu { label: s.chat_actions, at, items: actions.len(), onclose,
            ChatMenuItems { actions, onaction }
        }
    }
}

#[component]
fn ChatMenuItems(actions: Vec<ChatAction>, onaction: EventHandler<ChatAction>) -> Element {
    let s = use_strings();
    rsx! {
        for action in actions {
            MenuItem {
                key: "{action:?}",
                danger: action.is_danger(),
                onclick: move |()| onaction.call(action),
                {action.label(s)}
            }
        }
    }
}
