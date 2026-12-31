//! The chat list over the facade: a category, or search results.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::{Category, PeopleBook};
use pulse_core::ports::{SearchHit, SearchQuery};
use pulse_core::views::{AccountView, ChatListItem, ChatListQuery};
use pulse_core::{ConversationId, CoreResult};

use super::accounts::AccountBanners;
use super::chat_actions::{self, ListNoticeBanner};
use super::chat_search;
use super::encryption;
use super::env::AppEnv;
use super::forward::ForwardBanners;
use super::menu_commands::use_menu_commands;
use super::neighbours::{ListKey, Loaded, use_neighbours};
use super::new_chat;
use super::original;
use super::row_menu;
use super::search::{self, SearchFilters};
use super::state::{AppState, Pane};
use super::{join, key_check, lock, remind, send_later, unsubscribe};
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::{ChatListPanel, Tab};
use crate::view::chat_rows::{ChatRowView, row};
use crate::view::search::found_row;

/// The chat-list column.
#[component]
pub fn ChatsContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let query = search::use_query(move || state.search.cloned());
    let (pulse, clock, time_zone) = (env.pulse.clone(), env.clock.clone(), env.time_zone.clone());
    let items: Loaded = use_resource(move || {
        let list = ((state.category)(), (state.archive)());
        let filters = (state.search_filters)();
        let _ = (state.chats)();
        let text = query.read().clone().unwrap_or_default();
        let key = ListKey::read(state, &text);
        let query = filters.query(&text, clock.now(), &time_zone);
        let pulse = pulse.clone();
        async move { (key, Listed::load(pulse, list, query).await) }
    });
    let neighbours = use_neighbours(items, state);
    use_menu_commands(&env, state, neighbours);
    let rows = match &*items.read() {
        Some((_, Ok(listed))) => listed.rows(&env, &state.book.read(), s),
        _ => Vec::new(),
    };
    let pane = (state.pane)();
    let selected = match &pane {
        Pane::Conversation(id) => Some(*id),
        Pane::Forward(forward) => Some(forward.from),
        _ => None,
    };
    let tab = match pane {
        Pane::Settings => Tab::Settings,
        Pane::People => Tab::People,
        Pane::Files => Tab::Files,
        _ => Tab::Chats,
    };
    rsx! {
        ChatListPanel {
            rows,
            selected,
            category: (state.category)(),
            search: (state.search)(),
            search_focus: (state.search_focus)(),
            searching: search::is_searching(state),
            starred: (state.search_filters)().starred,
            archive: (state.archive)(),
            tab,
            unread: (state.unread)() > 0,
            banners: rsx! {
                AccountBanners { accounts: accounts.clone() }
                ListNoticeBanner {}
                ForwardBanners { accounts }
            },
            oncategory: move |category| {
                let mut chosen = state.category;
                chosen.set(category);
            },
            onsearch: move |text| {
                search::set_text(state, text);
            },
            onstarred: move |only| search::set_starred(state, only),
            filters: rsx! { SearchFilters { query } },
            onreset: (state.search_filters)().is_set().then(|| EventHandler::new(move |()| search::reset(state))),
            onopen: move |id| match &*items.peek() {
                Some((_, Ok(listed))) => listed.open(state, id),
                _ => open(state, id),
            },
            menu_for: (state.row_menu)().map(|menu| menu.chat),
            onmenu: move |(id, at)| row_menu::open(state, id, at),
            onarchive: move |shown| show_archive(state, shown),
            ontab: move |tab| switch_tab(state, tab),
            onnew_chat: move |()| new_chat::open(state, String::new()),
        }
    }
}

/// *Show archive* (`true`) and *Back to chats* (`false`): the list shows
/// the category's archived chats, or its main list.
pub fn show_archive(state: AppState, shown: bool) {
    let mut archive = state.archive;
    archive.set(shown);
}

/// A bottom tab: *Chats* leaves an open conversation open; *People*,
/// *Files* and *Settings* open with a fresh notice line.
pub(super) fn switch_tab(state: AppState, tab: Tab) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    let target = match tab {
        Tab::People => Pane::People,
        Tab::Files => Pane::Files,
        Tab::Settings => Pane::Settings,
        Tab::Chats => {
            if matches!(*pane.peek(), Pane::Settings | Pane::People | Pane::Files) {
                pane.set(Pane::Empty);
            }
            return;
        }
    };
    if *pane.peek() != target {
        notice.set(None);
        pane.set(target);
    }
}

/// Opens conversation `id` with a fresh notice line and file states. The
/// previous conversation's composer saves its draft as it unmounts; the
/// new one loads its own.
pub fn open(state: AppState, id: ConversationId) {
    let (mut pane, mut notice, mut files) = (state.pane, state.notice, state.files);
    // It would hide the message to be shown.
    original::close(state);
    if *pane.peek() == Pane::Conversation(id) {
        return;
    }
    notice.set(None);
    files.write().retain(|_, file| file.is_busy());
    // Nor does a question about the last chat, or about removing an account
    // (a clicked notification leaves Settings under it).
    chat_actions::cancel_delete(state);
    join::cancel(state);
    remind::cancel(state);
    send_later::cancel(state);
    unsubscribe::cancel(state);
    let mut removal = state.removal_question;
    removal.set(None);
    encryption::cancel(state);
    lock::forget(state);
    key_check::close(state);
    chat_search::close(state);
    pane.set(Pane::Conversation(id));
}

/// The chats the list shows.
pub(super) enum Listed {
    /// The category's main list or its archive.
    Chats(Vec<ChatListItem>),
    /// What the search found.
    Found(Vec<(ChatListItem, SearchHit)>),
}

impl Listed {
    /// Search results while `query` has something to look for, else the
    /// category's list.
    async fn load(
        pulse: Arc<dyn Pulse>,
        (category, archive): (Category, bool),
        query: SearchQuery,
    ) -> CoreResult<Self> {
        if !query.text.is_empty() || query.starred {
            return search::find(pulse, query).await.map(Self::Found);
        }
        let list = ChatListQuery::new(category);
        let list = if archive { list.archived() } else { list };
        pulse.chat_list(list).await.map(Self::Chats)
    }

    /// The chats, from the top.
    pub(super) fn ids(&self) -> Vec<ConversationId> {
        match self {
            Self::Chats(items) => items.iter().map(|item| item.conversation_id).collect(),
            Self::Found(found) => {
                let chats = found.iter().map(|(item, _)| item.conversation_id);
                chats.collect()
            }
        }
    }

    /// The rows as they show now, with the names of `book`.
    fn rows(&self, env: &AppEnv, book: &PeopleBook, s: &'static Strings) -> Vec<ChatRowView> {
        let (now, tz) = (env.clock.now(), &env.time_zone);
        match self {
            Self::Chats(items) => items
                .iter()
                .map(|item| row(item, book, now, tz, s))
                .collect(),
            Self::Found(found) => found
                .iter()
                .map(|(item, hit)| found_row(item, hit, book, now, tz, s))
                .collect(),
        }
    }

    /// Opens chat `id`, at the message it was found by if it was.
    pub(super) fn open(&self, state: AppState, id: ConversationId) {
        let hit = match self {
            Self::Chats(_) => None,
            Self::Found(found) => found.iter().find(|(item, _)| item.conversation_id == id),
        };
        match hit {
            Some((_, hit)) => search::open(state, id, hit.message_id),
            None => open(state, id),
        }
    }
}

#[cfg(test)]
#[path = "chats_tests.rs"]
mod tests;
