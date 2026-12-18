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
use super::env::AppEnv;
use super::state::{AppState, Pane};
use crate::context::use_strings;
use crate::screens::{ChatListPanel, Tab};
use crate::view::chat_rows::row;

/// How long typing pauses before a search runs.
const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// The chat-list column.
#[component]
pub fn ChatsContainer(accounts: Vec<AccountView>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let query = use_query(state);
    let pulse = env.pulse.clone();
    let items = use_resource(move || {
        let (_, category) = ((state.chats)(), (state.category)());
        let text = query.read().clone().unwrap_or_default();
        let pulse = pulse.clone();
        async move { load_rows(pulse, category, text).await }
    });
    let unread_chats = use_unread_chats(env.pulse.clone(), state);
    let now = env.clock.now();
    let rows: Vec<_> = items
        .read()
        .as_ref()
        .and_then(|loaded| loaded.as_ref().ok())
        .map(|items| {
            items
                .iter()
                .map(|item| row(item, now, &env.time_zone, s))
                .collect()
        })
        .unwrap_or_default();
    let pane = (state.pane)();
    let selected = match pane {
        Pane::Conversation(id) => Some(id),
        _ => None,
    };
    let searching = !(state.search)().trim().is_empty();
    rsx! {
        ChatListPanel {
            rows,
            selected,
            category: (state.category)(),
            search: (state.search)(),
            searching,
            tab: if pane == Pane::Settings { Tab::Settings } else { Tab::Chats },
            unread_elsewhere: (state.category)() != Category::Chat
                && unread_chats.read().as_ref().is_some_and(|unread| *unread),
            banners: rsx! { AccountBanners { accounts } },
            oncategory: move |category| {
                let mut chosen = state.category;
                chosen.set(category);
            },
            onsearch: move |text| {
                let mut search = state.search;
                search.set(text);
            },
            onopen: move |id| open(state, id),
            ontab: move |tab| switch_tab(state, tab),
        }
    }
}

/// A bottom tab: *Chats* leaves an open conversation open; *Settings*
/// opens with a fresh notice line.
fn switch_tab(state: AppState, tab: Tab) {
    let (mut pane, mut notice) = (state.pane, state.notice);
    match tab {
        Tab::Settings if *pane.peek() != Pane::Settings => {
            notice.set(None);
            pane.set(Pane::Settings);
        }
        Tab::Settings => {}
        Tab::Chats if *pane.peek() == Pane::Settings => pane.set(Pane::Empty),
        Tab::Chats => {}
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

/// The rows to show: search results while there is text, else the
/// category.
async fn load_rows(
    pulse: Arc<dyn Pulse>,
    category: Category,
    text: String,
) -> CoreResult<Vec<ChatListItem>> {
    if text.is_empty() {
        return pulse.chat_list(ChatListQuery::new(category)).await;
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

/// Whether a chat (not other mail) has unread messages: the dot on the
/// Chats tab while another category is shown.
async fn any_unread_chat(pulse: Arc<dyn Pulse>) -> bool {
    pulse
        .chat_list(ChatListQuery::new(Category::Chat))
        .await
        .is_ok_and(|items| items.iter().any(|item| item.unread_count > 0))
}
