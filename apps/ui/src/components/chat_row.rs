//! A row of the chat list (P09).

use dioxus::prelude::*;

use super::avatar::{Avatar, AvatarSize};
use super::icon::{Icon, IconName};
use super::menu::MenuPoint;
use crate::context::use_strings;
use crate::view::chat_rows::{ChatRowView, PreviewTone};
use crate::view::keys::{NavKey, is_plain};

/// A chat-list row: a button that opens the conversation. Only the
/// `focusable` row is in the tab order (roving `tabindex`); the arrows,
/// Home and End move between rows through `onkey`. A right click asks for
/// the chat's menu (`onmenu`); `menu_open` marks the row it is open for.
#[component]
pub fn ChatRow(
    row: ChatRowView,
    selected: bool,
    focusable: bool,
    #[props(default)] menu_open: bool,
    onopen: EventHandler<()>,
    onmenu: EventHandler<MenuPoint>,
    onkey: EventHandler<NavKey>,
    onmounted: Option<EventHandler<MountedEvent>>,
) -> Element {
    let s = use_strings();
    let preview_class = match row.preview_tone {
        PreviewTone::Normal => "preview",
        PreviewTone::Muted => "preview muted",
        PreviewTone::Danger => "preview danger",
    };
    rsx! {
        button {
            r#type: "button",
            class: "chat-row",
            "aria-current": if selected { "true" },
            "data-menu-open": if menu_open { "true" },
            tabindex: if focusable { "0" } else { "-1" },
            onclick: move |_| onopen.call(()),
            oncontextmenu: move |event| {
                event.prevent_default();
                let at = event.client_coordinates();
                onmenu.call(MenuPoint { x: at.x, y: at.y });
            },
            onkeydown: move |event| {
                let key = NavKey::from_key(&event.key().to_string());
                if let Some(key) = key.filter(|_| is_plain(event.modifiers())) {
                    event.prevent_default();
                    onkey.call(key);
                }
            },
            onmounted: move |event| {
                if let Some(handler) = onmounted {
                    handler.call(event);
                }
            },
            Avatar { initial: row.initial, tone: row.tone, photo: row.photo, size: AvatarSize::Row }
            span { class: "chat-row-text",
                span { class: "chat-row-top",
                    span { class: "title", {row.title} }
                    if row.blocked {
                        Mark { icon: IconName::Blocked, label: s.blocked }
                    } else if row.muted {
                        Mark { icon: IconName::Muted, label: s.muted }
                    }
                    if row.pinned {
                        Mark { icon: IconName::Pin, label: s.pinned }
                    }
                    span { class: "time", {row.time} }
                }
                span { class: "chat-row-bottom",
                    if let Some(reminder) = row.reminder {
                        span { class: "chat-tag", {reminder} }
                    }
                    span { class: preview_class, {row.preview} }
                    if let Some(badge) = row.unread {
                        span { class: if row.muted || row.blocked { "badge muted" } else { "badge" }, "aria-label": "{badge.label}", {badge.count} }
                    }
                }
            }
        }
    }
}

/// A small icon after the title that says how the chat is set.
#[component]
fn Mark(icon: IconName, label: &'static str) -> Element {
    rsx! {
        span { class: "chat-mark",
            Icon { name: icon, size: 14 }
            span { class: "visually-hidden", {label} }
        }
    }
}
