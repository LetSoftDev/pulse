//! Search over every chat (the field above the list): its text, the chats
//! it finds, and opening one at the message found.

use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::ports::{SearchHit, SearchQuery};
use pulse_core::views::ChatListItem;
use pulse_core::{ConversationId, CoreResult, MessageId};

use super::chat_search;
use super::chats;
use super::env::AppEnv;
use super::state::AppState;
use crate::components::SearchFilterBar;
use crate::context::use_strings;
use crate::view::search_filters::{SearchFilters as Filters, search_filters_view};

/// How long typing pauses before a search runs.
const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// The text of a search field, once typing pauses for [`SEARCH_PAUSE`] (at once when
/// it is cleared). A resource of its own, so a busy sync refreshing the
/// list cannot keep restarting the pause.
pub(super) fn use_query(field: impl Fn() -> String + 'static) -> Resource<String> {
    use_resource(move || {
        let text = field().trim().to_owned();
        async move {
            if !text.is_empty() {
                tokio::time::sleep(SEARCH_PAUSE).await;
            }
            text
        }
    })
}

/// The field's text changed. An empty one ends the search, and its filters
/// with it, unless it is the starred messages that are shown.
pub(super) fn set_text(state: AppState, text: String) {
    if text.trim().is_empty() && !state.search_filters.peek().starred {
        reset(state);
    }
    let mut search = state.search;
    search.set(text);
}

/// Shows the chats with starred messages, or no longer.
pub(super) fn set_starred(state: AppState, only: bool) {
    let mut filters = state.search_filters;
    if !only && state.search.peek().trim().is_empty() {
        // That ends the search.
        reset(state);
    } else {
        filters.write().starred = only;
    }
}

/// Whether the list shows what a search found: it has a text, or looks for
/// starred messages.
pub(super) fn is_searching(state: AppState) -> bool {
    !(state.search)().trim().is_empty() || (state.search_filters)().starred
}

/// Searches without filters again.
pub(super) fn reset(state: AppState) {
    let mut filters = state.search_filters;
    filters.set(Filters::default());
}

/// The filter bar; it offers those who sent what `query`, the text once
/// typing pauses, finds.
#[component]
pub(super) fn SearchFilters(query: Resource<String>) -> Element {
    let env = use_context::<AppEnv>();
    let state = use_context::<AppState>();
    let s = use_strings();
    let mut filters = state.search_filters;
    let senders = use_resource(move || {
        let _ = (state.chats)();
        let text = query.read().clone().unwrap_or_default();
        let query = filters().query(&text, env.clock.now(), &env.time_zone);
        let pulse = env.pulse.clone();
        // Best effort: without them there are still everyone and the user.
        async move { pulse.search_senders(query).await.unwrap_or_default() }
    });
    let senders = senders.read().clone().unwrap_or_default();
    rsx! {
        SearchFilterBar {
            view: search_filters_view(&filters(), &senders, &state.book.read(), s),
            onfrom: move |from| filters.write().from = from,
            onperiod: move |period| filters.write().period = period,
            onfiles: move |with_files| filters.write().with_files = with_files,
        }
    }
}

/// The chats (archived ones too) with a message that `query` finds, each
/// with its newest one, newest first.
pub(super) async fn find(
    pulse: Arc<dyn Pulse>,
    query: SearchQuery,
) -> CoreResult<Vec<(ChatListItem, SearchHit)>> {
    let hits = pulse.search(query).await?;
    let ids = hits.iter().map(|hit| hit.conversation_id).collect();
    // Without those that are gone, or whose account is being removed.
    let mut chats = pulse.chats(ids).await?.into_iter().peekable();
    let found = hits.into_iter().filter_map(|hit| {
        let item = chats.next_if(|item| item.conversation_id == hit.conversation_id)?;
        Some((item, hit))
    });
    Ok(found.collect())
}

/// Opens `chat` at `message`, highlighted.
pub(super) fn open(state: AppState, chat: ConversationId, message: MessageId) {
    chats::open(state, chat);
    chat_search::choose(state, message);
}
