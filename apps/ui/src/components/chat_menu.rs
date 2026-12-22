//! The chat menu in the conversation header (plan U39).

use dioxus::prelude::*;

use super::menu::{Menu, MenuItem};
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
}
