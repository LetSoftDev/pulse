//! P09: the chat-list column with search, categories, banners and the
//! bottom navigation.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::model::Category;

use crate::components::{ChatRow, Icon, IconName, SearchField, Segmented};
use crate::context::use_strings;
use crate::view::chat_rows::ChatRowView;
use crate::view::keys::list_move;

/// The three categories in switch order.
pub const CATEGORIES: [Category; 3] = [Category::Chat, Category::OtherMail, Category::Newsletter];

/// A tab of the bottom navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The chats.
    Chats,
    /// Settings.
    Settings,
}

/// The chat-list panel. `searching` means `rows` are search results (the
/// category switch is hidden then).
#[component]
pub fn ChatListPanel(
    rows: Vec<ChatRowView>,
    selected: Option<ConversationId>,
    category: Category,
    search: String,
    searching: bool,
    tab: Tab,
    #[props(default)] unread_elsewhere: bool,
    banners: Element,
    oncategory: EventHandler<Category>,
    onsearch: EventHandler<String>,
    onopen: EventHandler<ConversationId>,
    ontab: EventHandler<Tab>,
) -> Element {
    let s = use_strings();
    rsx! {
        section { class: "list", "aria-label": s.chats,
            ListHeader { category, search, searching, oncategory, onsearch }
            {banners}
            ChatRows { rows, selected, searching, onopen }
            BottomTabs { tab, unread_elsewhere, ontab }
        }
    }
}

/// The title, the search field and, unless searching, the categories.
#[component]
fn ListHeader(
    category: Category,
    search: String,
    searching: bool,
    oncategory: EventHandler<Category>,
    onsearch: EventHandler<String>,
) -> Element {
    let s = use_strings();
    let category_index = CATEGORIES.iter().position(|c| *c == category).unwrap_or(0);
    rsx! {
        header { class: "list-header",
            h1 { class: "list-title", {s.chats} }
            SearchField { value: search, label: s.search, oninput: move |text| onsearch.call(text) }
            if !searching {
                Segmented {
                    label: s.categories_label,
                    options: vec![
                        s.category_chats.to_owned(),
                        s.category_other.to_owned(),
                        s.category_newsletters.to_owned(),
                    ],
                    selected: category_index,
                    onselect: move |index: usize| oncategory.call(CATEGORIES[index]),
                }
            }
        }
    }
}

/// The rows, with arrow keys moving the focus between them.
#[component]
fn ChatRows(
    rows: Vec<ChatRowView>,
    selected: Option<ConversationId>,
    searching: bool,
    onopen: EventHandler<ConversationId>,
) -> Element {
    let s = use_strings();
    // By conversation, not position: rows are keyed by id, so a row that
    // moves keeps its element (and `onmounted` does not run again).
    let mut mounted = use_signal(HashMap::<ConversationId, Rc<MountedData>>::new);
    let len = rows.len();
    let ids: Rc<[ConversationId]> = rows.iter().map(|row| row.id).collect();
    // The selected row, else the first, is the one in the tab order.
    let focusable = rows
        .iter()
        .position(|row| Some(row.id) == selected)
        .unwrap_or(0);
    let empty = if searching {
        s.search_no_results
    } else {
        s.no_chats
    };
    rsx! {
        div { class: "rows",
            if rows.is_empty() {
                p { class: "empty", {empty} }
            }
            for (index, row) in rows.into_iter().enumerate() {
                ChatRow {
                    key: "{row.id}",
                    selected: Some(row.id) == selected,
                    focusable: index == focusable,
                    onopen: {
                        let id = row.id;
                        move |()| onopen.call(id)
                    },
                    onkey: {
                        let ids = Rc::clone(&ids);
                        move |key| {
                        let target = list_move(Some(index), len, key)
                            .and_then(|next| mounted.peek().get(&ids[next]).cloned());
                        if let Some(target) = target {
                            spawn(async move {
                                let _ = target.set_focus(true).await;
                            });
                        }
                    }},
                    onmounted: {
                        let id = row.id;
                        move |event: MountedEvent| {
                            mounted.write().insert(id, event.data());
                        }
                    },
                    row,
                }
            }
        }
    }
}

/// The bottom navigation; a dot on *Chats* when a chat elsewhere is unread.
#[component]
fn BottomTabs(tab: Tab, unread_elsewhere: bool, ontab: EventHandler<Tab>) -> Element {
    let s = use_strings();
    rsx! {
        nav { class: "tabs", "aria-label": s.nav_label,
            button {
                r#type: "button",
                "aria-current": if tab == Tab::Chats { "page" },
                onclick: move |_| ontab.call(Tab::Chats),
                span { class: "tab-icon",
                    Icon { name: IconName::Chats }
                    if unread_elsewhere {
                        span { class: "tab-dot", "aria-hidden": "true" }
                    }
                }
                {s.chats}
            }
            button {
                r#type: "button",
                "aria-current": if tab == Tab::Settings { "page" },
                onclick: move |_| ontab.call(Tab::Settings),
                span { class: "tab-icon", Icon { name: IconName::Settings } }
                {s.settings}
            }
        }
    }
}
