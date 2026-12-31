//! The messages of the open conversation, a page at a time.

use std::sync::Arc;

use dioxus::prelude::*;
use pulse_core::facade::Pulse;
use pulse_core::services::ConversationService;
use pulse_core::views::MessageView;
use pulse_core::{ConversationId, CoreResult, MessageId};

use super::state::AppState;
use crate::view::pages::{PAGE_SIZE, has_more, merge_older, refresh_newest};
use crate::view::timeline::first_unread;

/// The loaded part of a conversation.
#[derive(Clone, Copy)]
pub(super) struct Pages {
    /// The messages loaded, oldest first.
    pub(super) messages: Signal<Vec<MessageView>>,
    /// Whether older messages may exist.
    pub(super) more: Signal<bool>,
    /// Where *New* goes, decided on the first page (outer `None`: not yet).
    pub(super) new_from: Signal<Option<Option<MessageId>>>,
    /// An older page is loading.
    pub(super) loading: Signal<bool>,
}

impl Pages {
    /// Whether the first page is there (read in a reactive scope: it runs
    /// again once it is).
    pub(super) fn loaded(self) -> bool {
        self.new_from.read().is_some()
    }

    /// Whether `message` is loaded.
    pub(super) fn has(self, message: MessageId) -> bool {
        let messages = self.messages.peek();
        messages.iter().any(|view| view.message.id == message)
    }
}

/// The newest `wanted` messages, and whether there may be older ones.
async fn newest(
    pulse: &dyn Pulse,
    id: ConversationId,
    mut wanted: u32,
) -> CoreResult<(Vec<MessageView>, bool)> {
    let mut messages: Vec<MessageView> = Vec::new();
    loop {
        let limit = wanted.min(ConversationService::MAX_PAGE);
        let before = messages.first().map(|view| view.message.id);
        let page = pulse.conversation_page(id, before, limit).await?;
        let more = has_more(page.len(), limit);
        messages = merge_older(&messages, page);
        wanted -= limit;
        if !more || wanted == 0 {
            return Ok((messages, more));
        }
    }
}

/// The newest page, loaded on open. After every change to the conversation
/// all that is loaded is read again: somebody may have put an emoji on an
/// older message.
pub(super) fn use_pages(pulse: Arc<dyn Pulse>, id: ConversationId, state: AppState) -> Pages {
    let pages = Pages {
        messages: use_signal(Vec::new),
        more: use_signal(|| false),
        new_from: use_signal(|| None),
        loading: use_signal(|| false),
    };
    let _newest = use_resource(move || {
        let _ = (state.conversation)();
        let pulse = pulse.clone();
        async move {
            let Pages {
                mut messages,
                mut more,
                mut new_from,
                ..
            } = pages;
            let loaded = u32::try_from(messages.peek().len()).unwrap_or(u32::MAX);
            let Ok((page, older)) = newest(&*pulse, id, loaded.max(PAGE_SIZE)).await else {
                return;
            };
            if new_from.peek().is_none() {
                new_from.set(Some(first_unread(&page)));
            }
            let page_len = page.len();
            let merged = refresh_newest(&messages.peek(), page);
            // Nothing older is loaded.
            if merged.len() == page_len {
                more.set(older);
            }
            messages.set(merged);
        }
    });
    pages
}

/// Says that a page is loading while it lives: a jump that is given up in
/// the middle of one must not leave the chat loading for ever.
struct Loading(Signal<bool>);

impl Loading {
    fn start(mut loading: Signal<bool>) -> Self {
        loading.set(true);
        Self(loading)
    }
}

impl Drop for Loading {
    fn drop(&mut self) {
        // The chat may be gone, and its signals with it.
        if let Ok(mut loading) = self.0.try_write() {
            *loading = false;
        }
    }
}

/// *Show earlier messages* (and a jump to a search hit).
pub(super) async fn load_older(pulse: Arc<dyn Pulse>, id: ConversationId, pages: Pages) {
    let Pages {
        mut messages,
        mut more,
        loading,
        ..
    } = pages;
    if *loading.peek() {
        return;
    }
    let _loading = Loading::start(loading);
    let oldest = messages.peek().first().map(|view| view.message.id);
    if let Ok(page) = pulse.conversation_page(id, oldest, PAGE_SIZE).await {
        more.set(has_more(page.len(), PAGE_SIZE));
        let merged = merge_older(&messages.peek(), page);
        messages.set(merged);
    }
}
