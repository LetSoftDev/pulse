//! The search inside a chat (plan U42): the field, a close button and the
//! hits under it.

use dioxus::prelude::*;

use super::buttons::IconButton;
use super::fields::SearchField;
use super::icon::IconName;
use super::star::StarredToggle;
use crate::context::use_strings;
use crate::view::chat_search::{ChatSearchEvent, ChatSearchView};

/// Under the conversation header while the search is open. Escape or the
/// close button closes it; choosing a hit shows that message.
#[component]
pub fn ChatSearchPanel(search: ChatSearchView, onsearch: EventHandler<ChatSearchEvent>) -> Element {
    let s = use_strings();
    rsx! {
        div {
            class: "chat-search",
            role: "search",
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    event.prevent_default();
                    onsearch.call(ChatSearchEvent::Close);
                }
            },
            div { class: "chat-search-bar",
                SearchField {
                    value: search.text.clone(),
                    label: s.search_in_chat,
                    autofocus: true,
                    focus: search.focus,
                    oninput: move |text| onsearch.call(ChatSearchEvent::Text(text)),
                }
                StarredToggle {
                    pressed: search.starred,
                    ontoggle: move |starred| onsearch.call(ChatSearchEvent::Starred(starred)),
                }
                IconButton {
                    icon: IconName::Close,
                    label: s.close_search,
                    onclick: move |()| onsearch.call(ChatSearchEvent::Close),
                }
            }
            if search.no_results {
                p { class: "chat-search-empty", role: "status", {s.search_no_results} }
            } else if !search.hits.is_empty() {
                ul { class: "chat-search-hits",
                    for hit in search.hits {
                        li { key: "{hit.id}",
                            button {
                                r#type: "button",
                                class: "chat-search-hit",
                                onclick: move |_| onsearch.call(ChatSearchEvent::Choose(hit.id)),
                                span { class: "hit-snippet", {hit.snippet} }
                                span { class: "hit-date", {hit.date} }
                            }
                        }
                    }
                }
            }
        }
    }
}
