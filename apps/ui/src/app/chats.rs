//! The chat list over the facade: a category, or search results.

use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::model::Category;
use pulse_core::ports::SearchQuery;
use pulse_core::views::{AccountView, ChatListItem, ChatListQuery};
use pulse_core::{ConversationId, CoreResult};

use super::accounts::AccountBanners;
use super::chat_actions::{self, ListNoticeBanner};
use super::chat_search;
use super::env::AppEnv;
use super::forward::ForwardBanners;
use super::new_chat;
use super::original;
use super::row_menu;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::{ChatListPanel, Tab};
use crate::view::chat_rows::{ChatRowView, row};

/// How long typing pauses before a search runs.
pub(super) const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// The chat-list column.
#[component]
pub fn ChatsContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let query = use_query(state);
    let pulse = env.pulse.clone();
    let items = use_resource(move || {
        let list = ((state.category)(), (state.archive)());
        let _ = (state.chats)();
        let text = query.read().clone().unwrap_or_default();
        let pulse = pulse.clone();
        async move { load_rows(pulse, list, text).await }
    });
    let unread_chats = use_unread_chats(env.pulse.clone(), state);
    let rows = match &*items.read() {
        Some(Ok(items)) => rows_of(items, &env, s),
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
        _ => Tab::Chats,
    };
    rsx! {
        ChatListPanel {
            rows,
            selected,
            category: (state.category)(),
            search: (state.search)(),
            searching: !(state.search)().trim().is_empty(),
            archive: (state.archive)(),
            tab,
            unread: unread_chats.read().unwrap_or_default(),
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
                let mut search = state.search;
                search.set(text);
            },
            onopen: move |id| open(state, id),
            menu_for: (state.row_menu)().map(|menu| menu.chat),
            onmenu: move |(id, at)| row_menu::open(state, id, at),
            onarchive: move |shown| show_archive(state, shown),
            ontab: move |tab| switch_tab(state, tab),
            onnew_chat: move |()| new_chat::open(state, String::new()),
        }
    }
}

/// The list's rows as they show now.
fn rows_of(items: &[ChatListItem], env: &AppEnv, s: &'static Strings) -> Vec<ChatRowView> {
    let now = env.clock.now();
    items
        .iter()
        .map(|item| row(item, now, &env.time_zone, s))
        .collect()
}

/// *Show archive* (`true`) and *Back to chats* (`false`): the list shows
/// the category's archived chats, or its main list.
pub fn show_archive(state: AppState, shown: bool) {
    let mut archive = state.archive;
    archive.set(shown);
}

/// A bottom tab: *Chats* leaves an open conversation open; *People* and
/// *Settings* open with a fresh notice line.
fn switch_tab(state: AppState, tab: Tab) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    let target = match tab {
        Tab::People => Pane::People,
        Tab::Settings => Pane::Settings,
        Tab::Chats => {
            if matches!(*pane.peek(), Pane::Settings | Pane::People) {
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
    if *pane.peek() == Pane::Conversation(id) {
        return;
    }
    notice.set(None);
    files.write().clear();
    // Nor does a question about the last chat's message, or about removing
    // an account (a clicked notification leaves Settings under it).
    chat_actions::cancel_delete(state);
    let mut removal = state.removal_question;
    removal.set(None);
    chat_search::close(state);
    original::close(state);
    pane.set(Pane::Conversation(id));
}

/// The search text, once typing pauses for [`SEARCH_PAUSE`] (at once when
/// it is cleared). A resource of its own, so a busy sync refreshing the
/// list cannot keep restarting the pause.
fn use_query(state: AppState) -> Resource<String> {
    use_resource(move || {
        let text = (state.search)().trim().to_owned();
        async move {
            if !text.is_empty() {
                tokio::time::sleep(SEARCH_PAUSE).await;
            }
            text
        }
    })
}

/// The rows to show: search results (archived chats too) while there is
/// text, else the category's main list or its archive.
async fn load_rows(
    pulse: Arc<dyn Pulse>,
    (category, archive): (Category, bool),
    text: String,
) -> CoreResult<Vec<ChatListItem>> {
    if text.is_empty() {
        let list = ChatListQuery::new(category);
        let list = if archive { list.archived() } else { list };
        return pulse.chat_list(list).await;
    }
    let hits = pulse.search(SearchQuery::new(text)).await?;
    let mut seen = Vec::new();
    let mut rows = Vec::new();
    for hit in hits {
        if seen.contains(&hit.conversation_id) {
            continue;
        }
        seen.push(hit.conversation_id);
        // A hit in a conversation that is gone (or whose account is being
        // removed) is skipped.
        if let Ok(item) = pulse.chat(hit.conversation_id).await {
            rows.push(item);
        }
    }
    Ok(rows)
}

/// Whether a chat has unread messages, read again when the chats change.
fn use_unread_chats(pulse: Arc<dyn Pulse>, state: AppState) -> Resource<bool> {
    use_resource(move || {
        let _ = (state.chats)();
        let pulse = pulse.clone();
        async move { any_unread_chat(pulse).await }
    })
}

/// Whether a chat (not other mail, not a muted one) has unread messages:
/// the dot on the Chats tab.
async fn any_unread_chat(pulse: Arc<dyn Pulse>) -> bool {
    pulse
        .chat_list(ChatListQuery::new(Category::Chat))
        .await
        .is_ok_and(|items| {
            items
                .iter()
                .any(|item| item.unread_count > 0 && !item.muted)
        })
}
