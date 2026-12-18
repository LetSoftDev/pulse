//! A row of the chat list (P09).

use dioxus::prelude::*;

use super::avatar::{Avatar, AvatarSize};
use crate::view::chat_rows::{ChatRowView, PreviewTone};
use crate::view::keys::NavKey;

/// A chat-list row: a button that opens the conversation. Only the
/// `focusable` row is in the tab order (roving `tabindex`); the arrows,
/// Home and End move between rows through `onkey`.
#[component]
pub fn ChatRow(
    row: ChatRowView,
    selected: bool,
    focusable: bool,
    onopen: EventHandler<()>,
    onkey: EventHandler<NavKey>,
    onmounted: Option<EventHandler<MountedEvent>>,
) -> Element {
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
            tabindex: if focusable { "0" } else { "-1" },
            onclick: move |_| onopen.call(()),
            onkeydown: move |event| {
                if let Some(key) = NavKey::from_key(&event.key().to_string()) {
                    event.prevent_default();
                    onkey.call(key);
                }
            },
            onmounted: move |event| {
                if let Some(handler) = onmounted {
                    handler.call(event);
                }
            },
            Avatar { initial: row.initial, tone: row.tone, size: AvatarSize::Row }
            span { class: "chat-row-text",
                span { class: "chat-row-top",
                    span { class: "title", {row.title} }
                    span { class: "time", {row.time} }
                }
                span { class: "chat-row-bottom",
                    span { class: preview_class, {row.preview} }
                    if let Some(badge) = row.unread {
                        span { class: "badge", "aria-label": "{badge.label}", {badge.count} }
                    }
                }
            }
        }
    }
}
