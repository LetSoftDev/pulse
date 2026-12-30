//! P09: the chat-list column with search, categories, banners and the
//! bottom navigation.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dioxus::html::ScrollBehavior;
use dioxus::html::geometry::PixelsVector2D;
use dioxus::prelude::*;
use pulse_core::ConversationId;
use pulse_core::model::Category;

use crate::components::{
    ChatRow, Icon, IconButton, IconName, MenuPoint, NothingFound, SearchField, Segmented,
};
use crate::context::use_strings;
use crate::view::chat_rows::ChatRowView;
use crate::view::keys::{NavKey, list_move};
use crate::view::scrolling::out_of_sight;

pub use crate::view::chat_menu::CATEGORIES;

/// A tab of the bottom navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The chats.
    Chats,
    /// The people the user writes with (plan U38).
    People,
    /// The files of every chat.
    Files,
    /// Settings.
    Settings,
}

/// The chat-list panel. `searching` means `rows` are search results (the
/// category switch and the archive button are hidden then); `archive`,
/// that they are the category's archived chats. `filters` is the bar under
/// the search field; `onreset`, there while a filter is set, clears them
/// when nothing was found. `menu_for` is the chat
/// whose menu a right click opened (`onmenu`).
#[component]
pub fn ChatListPanel(
    rows: Vec<ChatRowView>,
    selected: Option<ConversationId>,
    #[props(default)] menu_for: Option<ConversationId>,
    category: Category,
    search: String,
    #[props(default)] search_focus: u64,
    searching: bool,
    #[props(default)] filters: Option<Element>,
    #[props(default)] onreset: Option<EventHandler<()>>,
    #[props(default)] archive: bool,
    tab: Tab,
    #[props(default)] unread: bool,
    banners: Element,
    oncategory: EventHandler<Category>,
    onsearch: EventHandler<String>,
    onopen: EventHandler<ConversationId>,
    onmenu: EventHandler<(ConversationId, MenuPoint)>,
    onarchive: EventHandler<bool>,
    ontab: EventHandler<Tab>,
    onnew_chat: EventHandler<()>,
) -> Element {
    let s = use_strings();
    // Search results come from every chat, archived or not.
    let archive = archive && !searching;
    rsx! {
        section { class: "list", "aria-label": s.chats,
            ListHeader { category, search, search_focus, searching, filters, oncategory, onsearch, onnew_chat }
            {banners}
            ChatRows { rows, selected, menu_for, searching, onreset, archive, onopen, onmenu, onarchive }
            BottomTabs { tab, unread, ontab }
        }
    }
}

/// The title with *New chat*, the search field and the categories or,
/// while searching, the filters.
#[component]
fn ListHeader(
    category: Category,
    search: String,
    search_focus: u64,
    searching: bool,
    filters: Option<Element>,
    oncategory: EventHandler<Category>,
    onsearch: EventHandler<String>,
    onnew_chat: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let category_index = CATEGORIES.iter().position(|c| *c == category).unwrap_or(0);
    rsx! {
        header { class: "list-header",
            div { class: "list-title-row",
                h1 { class: "list-title", {s.chats} }
                IconButton { icon: IconName::Plus, label: s.new_chat, accent: true, onclick: onnew_chat }
            }
            SearchField { value: search, label: s.search, focus: search_focus, oninput: move |text| onsearch.call(text) }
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
            } else if let Some(filters) = filters {
                {filters}
            }
        }
    }
}

/// The rows, with arrow keys moving the focus between them; *Back to
/// chats* above the archive, *Show archive* under the main list.
#[component]
fn ChatRows(
    rows: Vec<ChatRowView>,
    selected: Option<ConversationId>,
    menu_for: Option<ConversationId>,
    searching: bool,
    onreset: Option<EventHandler<()>>,
    archive: bool,
    onopen: EventHandler<ConversationId>,
    onmenu: EventHandler<(ConversationId, MenuPoint)>,
    onarchive: EventHandler<bool>,
) -> Element {
    let s = use_strings();
    // By conversation, not position: rows are keyed by id, so a row that
    // moves keeps its element (and `onmounted` does not run again).
    let mut mounted = use_signal(HashMap::<ConversationId, Rc<MountedData>>::new);
    let ids: Rc<[ConversationId]> = rows.iter().map(|row| row.id).collect();
    // The elements of rows that are gone have become those of others.
    let shown: HashSet<_> = ids.iter().copied().collect();
    if mounted.peek().keys().any(|id| !shown.contains(id)) {
        mounted.write().retain(|id, _| shown.contains(id));
    }
    let mut list = use_signal(|| None::<Rc<MountedData>>);
    use_effect(use_reactive!(|selected| show_row(mounted, list, selected)));
    // The selected row, else the first, is the one in the tab order.
    let focusable = rows
        .iter()
        .position(|row| Some(row.id) == selected)
        .unwrap_or(0);
    rsx! {
        div { class: "rows", onmounted: move |event| list.set(Some(event.data())),
            if archive {
                button { r#type: "button", class: "btn-text archive-toggle", onclick: move |_| onarchive.call(false), {s.back_to_chats} }
            }
            if rows.is_empty() {
                NoRows { searching, onreset, archive }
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
                    menu_open: Some(row.id) == menu_for,
                    onmenu: {
                        let id = row.id;
                        move |at| onmenu.call((id, at))
                    },
                    onkey: {
                        let ids = Rc::clone(&ids);
                        move |key| move_focus(mounted, &ids, index, key)
                    },
                    onmounted: {
                        let id = row.id;
                        move |event: MountedEvent| {
                            mounted.write().insert(id, event.data());
                        }
                    },
                    row,
                }
            }
            if !archive && !searching {
                button { r#type: "button", class: "btn-text archive-toggle", onclick: move |_| onarchive.call(true), {s.show_archive} }
            }
        }
    }
}

/// Scrolls `list` so far that the row of the chat just opened is seen: a key
/// opens chats that are out of sight. Measured here, since Dioxus 0.7 loses
/// the option of `scrollIntoView` that leaves a row in sight alone.
fn show_row(
    mounted: Signal<HashMap<ConversationId, Rc<MountedData>>>,
    list: Signal<Option<Rc<MountedData>>>,
    opened: Option<ConversationId>,
) {
    let row = opened.and_then(|id| mounted.peek().get(&id).cloned());
    let (Some(row), Some(list)) = (row, list.peek().clone()) else {
        return;
    };
    spawn(async move {
        // Best effort: a renderer that cannot measure leaves the list.
        let (Ok(row), Ok(shown), Ok(offset)) = (
            row.get_client_rect().await,
            list.get_client_rect().await,
            list.get_scroll_offset().await,
        ) else {
            return;
        };
        let missing = out_of_sight(row.y_range(), shown.y_range());
        if missing != 0.0 {
            let to = PixelsVector2D::new(offset.x, offset.y + missing);
            let _ = list.scroll(to, ScrollBehavior::Instant).await;
        }
    });
}

/// Moves the focus from row `index` as `key` asks.
fn move_focus(
    mounted: Signal<HashMap<ConversationId, Rc<MountedData>>>,
    ids: &[ConversationId],
    index: usize,
    key: NavKey,
) {
    let target = list_move(Some(index), ids.len(), key)
        .and_then(|next| mounted.peek().get(&ids[next]).cloned());
    if let Some(target) = target {
        spawn(async move {
            let _ = target.set_focus(true).await;
        });
    }
}

/// In place of an empty list; after a search with filters, *Reset filters*.
#[component]
fn NoRows(searching: bool, onreset: Option<EventHandler<()>>, archive: bool) -> Element {
    let s = use_strings();
    rsx! {
        if searching {
            NothingFound {}
            if let Some(onreset) = onreset {
                button { r#type: "button", class: "btn-text archive-toggle", onclick: move |_| onreset.call(()), {s.reset_filters} }
            }
        } else {
            p { class: "empty", if archive { {s.archive_empty} } else { {s.no_chats} } }
        }
    }
}

/// The bottom navigation; a dot on *Chats* while a chat is unread.
#[component]
fn BottomTabs(tab: Tab, unread: bool, ontab: EventHandler<Tab>) -> Element {
    let s = use_strings();
    rsx! {
        nav { class: "tabs", "aria-label": s.nav_label,
            button {
                r#type: "button",
                "aria-current": if tab == Tab::Chats { "page" },
                onclick: move |_| ontab.call(Tab::Chats),
                span { class: "tab-icon",
                    Icon { name: IconName::Chats }
                    if unread {
                        span { class: "tab-dot", "aria-hidden": "true" }
                        span { class: "visually-hidden", {s.unread_chats} }
                    }
                }
                {s.chats}
            }
            button {
                r#type: "button",
                "aria-current": if tab == Tab::People { "page" },
                onclick: move |_| ontab.call(Tab::People),
                span { class: "tab-icon", Icon { name: IconName::People } }
                {s.people}
            }
            button {
                r#type: "button",
                "aria-current": if tab == Tab::Files { "page" },
                onclick: move |_| ontab.call(Tab::Files),
                span { class: "tab-icon", Icon { name: IconName::File } }
                {s.files}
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
