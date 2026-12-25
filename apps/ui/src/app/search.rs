//! Search over every chat (the field above the list): its text, the chats
//! it finds, and opening one at the message found.

use std::sync::Arc;
use std::time::Duration;

use dioxus::prelude::*;
use pulse_core::CoreResult;
use pulse_core::facade::Pulse;
use pulse_core::ports::{SearchHit, SearchQuery};
use pulse_core::views::ChatListItem;

use super::chat_search;
use super::chats;
use super::state::AppState;

/// How long typing pauses before a search runs.
pub(super) const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// The search text, once typing pauses for [`SEARCH_PAUSE`] (at once when
/// it is cleared). A resource of its own, so a busy sync refreshing the
/// list cannot keep restarting the pause.
pub(super) fn use_query(state: AppState) -> Resource<String> {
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

/// The chats (archived ones too) with a message that matches `text`, each
/// with its newest one, newest first.
pub(super) async fn find(
    pulse: Arc<dyn Pulse>,
    text: String,
) -> CoreResult<Vec<(ChatListItem, SearchHit)>> {
    let hits = pulse
        .search(SearchQuery::new(text).newest_per_chat())
        .await?;
    let mut found = Vec::new();
    for hit in hits {
        // A hit in a conversation that is gone (or whose account is being
        // removed) is skipped.
        if let Ok(item) = pulse.chat(hit.conversation_id).await {
            found.push((item, hit));
        }
    }
    Ok(found)
}

/// Opens the chat of `hit` at the message found, highlighted.
pub(super) fn open(state: AppState, hit: &SearchHit) {
    chats::open(state, hit.conversation_id);
    chat_search::choose(state, hit.message_id);
}
