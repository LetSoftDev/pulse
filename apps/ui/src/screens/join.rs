//! The dialog that asks whose chat to join with this one (ADR 0036).

use dioxus::prelude::*;

use crate::components::{FieldKind, PeopleList, TextButton, TextField};
use crate::context::use_strings;
use crate::view::join::SHOWN;
use crate::view::people::PersonRowView;

/// A modal dialog: the `people` matching `search`, each with their addresses.
/// Picking one only leads to the question. `name` is whom they are joined
/// with; `more`: the list leaves somebody out. Escape cancels.
#[component]
pub fn JoinDialog(
    #[props(into)] name: String,
    #[props(into)] search: String,
    people: Vec<PersonRowView>,
    more: bool,
    onsearch: EventHandler<String>,
    onchoose: EventHandler<PersonRowView>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let searching = !search.trim().is_empty();
    rsx! {
        div { class: "dialog-backdrop",
            div {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                "aria-describedby": "dialog-text",
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        event.prevent_default();
                        oncancel.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title", {(s.join_title)(&name)} }
                div { id: "dialog-text", class: "dialog-text",
                    p { {s.join_text} }
                }
                TextField {
                    id: "join-search",
                    label: s.new_chat_field,
                    value: search,
                    kind: FieldKind::Text,
                    autofocus: true,
                    oninput: move |text| onsearch.call(text),
                }
                div { class: "join-people",
                    PeopleList { people, searching, busy: false, onchoose }
                    if more {
                        p { class: "people-note", {(s.first_shown)(SHOWN)} }
                    }
                }
                div { class: "dialog-actions",
                    TextButton { label: s.cancel, onclick: oncancel }
                }
            }
        }
    }
}
