//! *Next chat* and *Previous chat* over the list on screen.

use dioxus::prelude::*;
use pulse_core::CoreResult;
use pulse_core::model::Category;

use super::chats::Listed;
use super::state::{AppState, Pane};
use crate::view::neighbour::{Place, Step, neighbour};
use crate::view::search_filters::SearchFilters;

/// Which list the user asked for. The one that is loaded may still be the
/// last one: opening a chat marks it read, so a key must not take it for the
/// new one. No `Debug`: it holds what the user searches for.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ListKey {
    category: Category,
    archive: bool,
    search: String,
    filters: SearchFilters,
}

impl ListKey {
    /// The list asked for now, with `search` for the text of the search;
    /// whoever reads it follows the other signals.
    pub(super) fn read(state: AppState, search: &str) -> Self {
        Self {
            category: (state.category)(),
            archive: (state.archive)(),
            search: search.trim().to_owned(),
            filters: (state.search_filters)(),
        }
    }
}

/// The chat list as it is loaded, and which one it is.
pub(super) type Loaded = Resource<(ListKey, CoreResult<Listed>)>;

/// The way through the chat list.
#[derive(Clone, Copy)]
pub(super) struct Neighbours {
    loaded: Loaded,
    place: CopyValue<Option<(ListKey, Place)>>,
}

/// Remembers where in the list the open chat is, also once it has left the
/// list or was closed.
pub(super) fn use_neighbours(loaded: Loaded, state: AppState) -> Neighbours {
    let mut place = use_hook(|| CopyValue::new(None));
    use_effect(move || {
        if let Some((key, Ok(listed))) = &*loaded.read()
            && let Some(now) = place_of(&state.pane.read(), listed)
        {
            place.set(Some((key.clone(), now)));
        }
    });
    Neighbours { loaded, place }
}

impl Neighbours {
    /// Opens the neighbour, as a click on its row does. Nothing happens at
    /// the ends of the list and while another one is being loaded.
    pub(super) fn open(self, state: AppState, step: Step) {
        let loaded = self.loaded.peek();
        let Some((key, Ok(listed))) = &*loaded else {
            return;
        };
        if *key != ListKey::read(state, &state.search.peek()) {
            return;
        }
        // The effect may not have run since the last key.
        let now = place_of(&state.pane.peek(), listed);
        let place = now.or_else(|| self.remembered(key, state));
        if let Some(chat) = neighbour(&listed.ids(), place.as_ref(), step) {
            listed.open(state, chat);
        }
    }

    /// The place in the list `key` the user left last, unless a chat from
    /// elsewhere is open.
    fn remembered(self, key: &ListKey, state: AppState) -> Option<Place> {
        let place = self.place.peek();
        let (_, place) = place.as_ref().filter(|(list, _)| list == key)?;
        let open = state.open_conversation();
        open.is_none_or(|chat| chat == place.chat())
            .then(|| place.clone())
    }
}

fn place_of(pane: &Pane, listed: &Listed) -> Option<Place> {
    match pane {
        Pane::Conversation(chat) => Place::new(*chat, &listed.ids()),
        _ => None,
    }
}
