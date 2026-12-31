//! Search inside the open chat over the facade (plan U42): the field's
//! hits, and jumping to a chosen one.

use std::sync::Arc;

use dioxus::prelude::*;
use jiff::tz::TimeZone;
use pulse_core::facade::Pulse;
use pulse_core::ports::{SearchHit, SearchQuery};
use pulse_core::{ConversationId, MessageId, Timestamp};

use super::pages::{Pages, load_older};
use super::search::use_query;
use super::state::AppState;
use crate::i18n::{Strings, error_text};
use crate::view::chat_search::{ChatSearchEvent, ChatSearchView, Highlight, hit_rows};

/// How many older pages a jump loads at most before it gives up: a hit
/// further back waits until the user chooses it again, rather than loading
/// the whole history at once.
const MAX_JUMP_PAGES: usize = 20;

/// The header's search button and ⌘F: shows the empty field, or goes back
/// to the one that shows.
pub fn open(state: AppState) {
    let (mut search, mut focus) = (state.chat_search, state.chat_search_focus);
    if search.peek().is_none() {
        search.set(Some(String::new()));
    } else {
        focus += 1;
    }
}

/// The field's text changed.
pub fn set_text(state: AppState, text: String) {
    let mut search = state.chat_search;
    search.set(Some(text));
}

/// Only starred messages are looked for, or all.
pub fn set_starred(state: AppState, only: bool) {
    let mut starred = state.chat_search_starred;
    starred.set(only);
}

/// A hit was chosen: the chat loads back to it and highlights it, again if
/// it was the last one chosen.
pub fn choose(state: AppState, message: MessageId) {
    let mut highlight = state.highlight;
    let turn = highlight.peek().map_or(0, |last| last.turn + 1);
    highlight.set(Some(Highlight { message, turn }));
}

/// Closes the search and drops the highlight (also when another chat
/// opens).
pub fn close(state: AppState) {
    let (mut search, mut highlight) = (state.chat_search, state.highlight);
    set_starred(state, false);
    search.set(None);
    highlight.set(None);
}

/// What the pane's search events do.
pub fn handler(state: AppState) -> EventHandler<ChatSearchEvent> {
    EventHandler::new(move |event| match event {
        ChatSearchEvent::Open => open(state),
        ChatSearchEvent::Text(text) => set_text(state, text),
        ChatSearchEvent::Starred(only) => set_starred(state, only),
        ChatSearchEvent::Choose(message) => choose(state, message),
        ChatSearchEvent::Close => close(state),
    })
}

/// The hits for the field's text in conversation `id`, once typing pauses
/// as long as in the chat list (250 ms), read again when a star was put on a
/// message or taken off; `None` while there is nothing to look for. A
/// failed search says why on the notice line and shows no hits.
pub fn use_hits(
    pulse: Arc<dyn Pulse>,
    id: ConversationId,
    state: AppState,
    s: &'static Strings,
) -> Resource<Option<Vec<SearchHit>>> {
    let text = use_query(move || (state.chat_search)().unwrap_or_default());
    use_resource(move || {
        let text = text().unwrap_or_default();
        let starred = (state.chat_search_starred)();
        if starred {
            let _ = (state.conversation)();
        }
        let (pulse, mut notice) = (pulse.clone(), state.notice);
        async move {
            if text.is_empty() && !starred {
                return None;
            }
            let query = SearchQuery {
                starred,
                ..SearchQuery::new(text).in_conversation(id)
            };
            match pulse.search(query).await {
                Ok(hits) => Some(hits),
                Err(error) => {
                    notice.set(Some(error_text(s, &error).headline.to_owned()));
                    Some(Vec::new())
                }
            }
        }
    })
}

/// The search as the pane shows it; `None` while it is closed. `found`:
/// the hits of the last search that finished, if one did.
pub fn view(
    state: AppState,
    found: Option<&[SearchHit]>,
    now: Timestamp,
    tz: &TimeZone,
    s: &Strings,
) -> Option<ChatSearchView> {
    let text = (state.chat_search)()?;
    let starred = (state.chat_search_starred)();
    Some(ChatSearchView {
        hits: found
            .map(|hits| hit_rows(hits, now, tz, s))
            .unwrap_or_default(),
        no_results: (starred || !text.trim().is_empty())
            && found.is_some_and(<[SearchHit]>::is_empty),
        text,
        starred,
        focus: (state.chat_search_focus)(),
    })
}

/// Loads older pages of conversation `id` while the highlighted message
/// is not among them, at most [`MAX_JUMP_PAGES`], then says so; the bubble scrolls
/// itself into view once it shows. In a chat that just opened it waits for
/// the first page.
pub(super) fn use_jump(
    pulse: Arc<dyn Pulse>,
    id: ConversationId,
    pages: Pages,
    state: AppState,
    s: &'static Strings,
) {
    let _jump = use_resource(move || {
        let target = (state.highlight)().filter(|_| pages.loaded());
        let (pulse, mut notice) = (pulse.clone(), state.notice);
        async move {
            let Some(Highlight { message, .. }) = target else {
                return;
            };
            for _ in 0..MAX_JUMP_PAGES {
                if pages.has(message) || !*pages.more.peek() {
                    return;
                }
                load_older(pulse.clone(), id, pages).await;
            }
            if !pages.has(message) {
                notice.set(Some(s.message_further_back.to_owned()));
            }
        }
    });
}
