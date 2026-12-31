//! The search screens of the gallery: found chats with the filters over
//! them, and a search that found nothing.

use dioxus::prelude::*;
use pulse_core::model::{Category, Direction, MessageStatus, PeopleBook};
use pulse_core::ports::SearchHit;
use pulse_core::{Mailbox, MessageId};

use super::fixtures::{NOW, address, at, item, zone};
use crate::components::SearchFilterBar;
use crate::context::use_strings;
use crate::i18n::Strings;
use crate::screens::{ChatListPanel, DesktopLayout, EmptyPane, Tab};
use crate::view::chat_rows::ChatRowView;
use crate::view::search::found_row;
use crate::view::search_filters::{FromFilter, Period, SearchFilters, search_filters_view};

/// The chats a search for "van" found.
fn found_rows(s: &Strings) -> Vec<ChatRowView> {
    let sent = (Direction::Outgoing, MessageStatus::Sent);
    let received = (Direction::Incoming, MessageStatus::Received);
    let found = [
        (
            item(5, "Julia", "Thanks!", at(0, 11, 5), 0, sent),
            "…of course, you can borrow my van on Friday, just…",
            at(-2, 11, 5),
        ),
        (
            item(1, "Anna", "Shall I say 10?", at(0, 14, 52), 2, received),
            "A van will not fit into that street",
            at(-40, 19, 0),
        ),
    ];
    found
        .into_iter()
        .map(|(item, snippet, date)| {
            let hit = SearchHit {
                message_id: MessageId::new(),
                conversation_id: item.conversation_id,
                account_id: item.account_id,
                snippet: snippet.to_owned(),
                date,
            };
            found_row(&item, &hit, &PeopleBook::default(), NOW, &zone(), s)
        })
        .collect()
}

fn screen(rows: Vec<ChatRowView>, filters: &SearchFilters, s: &Strings) -> Element {
    let senders = [
        Mailbox::new(address("julia@pulse.example"), Some("Julia".into())),
        Mailbox::new(address("anna@pulse.example"), Some("Anna".into())),
    ];
    let onreset = filters.is_set().then(|| EventHandler::new(|()| {}));
    let view = search_filters_view(filters, &senders, &PeopleBook::default(), s);
    rsx! {
        DesktopLayout {
            list: rsx! {
                ChatListPanel {
                    rows,
                    selected: None,
                    category: Category::Chat,
                    search: if filters.starred { "" } else { "van" },
                    searching: true,
                    starred: filters.starred,
                    filters: rsx! {
                        SearchFilterBar { view, onfrom: |_| {}, onperiod: |_| {}, onfiles: |_| {} }
                    },
                    onreset,
                    tab: Tab::Chats,
                    banners: rsx! {},
                    oncategory: |_| {},
                    onsearch: |_| {},
                    onopen: |_| {},
                    onmenu: |_| {},
                    onarchive: |_| {},
                    ontab: |_| {},
                    onnew_chat: |()| {},
                }
            },
            pane: rsx! { EmptyPane {} },
        }
    }
}

/// Found chats, no filter set.
pub(super) fn search_results() -> Element {
    let s = use_strings();
    screen(found_rows(s), &SearchFilters::default(), s)
}

/// Every filter set, and nothing found.
pub(super) fn search_nothing() -> Element {
    let s = use_strings();
    let filters = SearchFilters {
        from: FromFilter::Me,
        period: Period::Days {
            first: "2026-12-01".into(),
            last: "2026-12-15".into(),
        },
        with_files: true,
        starred: false,
    };
    screen(Vec::new(), &filters, s)
}

/// The chats with starred messages; no words are needed for them.
pub(super) fn search_starred() -> Element {
    let s = use_strings();
    let filters = SearchFilters {
        starred: true,
        ..SearchFilters::default()
    };
    screen(found_rows(s), &filters, s)
}
