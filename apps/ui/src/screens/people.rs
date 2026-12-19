//! The *People* tab (plan U38): everyone the user exchanges mail with,
//! with a search field; choosing someone opens the chat with them.

use dioxus::prelude::*;

use crate::components::{PersonRow, SearchField};
use crate::context::use_strings;
use crate::view::people::PersonRowView;

/// The people pane. `people` match `search` (the core filters them);
/// `notice` is the pane's notice line (a chat that could not start).
#[component]
pub fn PeoplePane(
    search: String,
    people: Vec<PersonRowView>,
    notice: Option<String>,
    #[props(default)] busy: bool,
    onsearch: EventHandler<String>,
    onchoose: EventHandler<PersonRowView>,
) -> Element {
    let s = use_strings();
    let searching = !search.trim().is_empty();
    rsx! {
        section { class: "conversation people", "aria-label": s.people,
            header { class: "conversation-header",
                h2 { class: "conversation-title", {s.people} }
            }
            div { class: "people-body",
                SearchField { value: search, label: s.search, oninput: move |text| onsearch.call(text) }
                if let Some(notice) = notice {
                    p { class: "notice", role: "status", {notice} }
                }
                PeopleList { people, searching, busy, onchoose }
            }
        }
    }
}

/// The people as buttons, or what an empty list means: nobody yet, or
/// nobody matching what was typed. While `busy` (a chat is starting) the
/// list waits.
#[component]
pub(crate) fn PeopleList(
    people: Vec<PersonRowView>,
    searching: bool,
    busy: bool,
    onchoose: EventHandler<PersonRowView>,
) -> Element {
    let s = use_strings();
    if people.is_empty() {
        let text = if searching {
            s.search_no_results
        } else {
            s.no_people
        };
        return rsx! { p { class: "empty", {text} } };
    }
    rsx! {
        ul { class: "people-list", "aria-busy": if busy { "true" },
            for person in people {
                li { key: "{person.address}",
                    PersonRow {
                        person: person.clone(),
                        onchoose: move |()| {
                            if !busy {
                                onchoose.call(person.clone());
                            }
                        },
                    }
                }
            }
        }
    }
}
