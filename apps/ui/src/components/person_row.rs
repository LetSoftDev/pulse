//! People in a list (People, P11 *New chat*, *Forward message*).

use dioxus::prelude::*;

use super::avatar::{Avatar, AvatarSize};
use crate::context::use_strings;
use crate::view::people::PersonRowView;

/// A button with the person's avatar, name and address; `onchoose` when
/// it is pressed. A person with no name shows the address once, unless they
/// have several. `last` is
/// the day of the last message; `current` marks the one whose card shows.
#[component]
pub fn PersonRow(
    person: PersonRowView,
    #[props(into)] last: Option<String>,
    #[props(default)] current: bool,
    onchoose: EventHandler<()>,
) -> Element {
    let named = person.title != person.address || !person.joined.is_empty();
    let addresses = person.addresses().join(", ");
    rsx! {
        button {
            r#type: "button",
            class: "person-row",
            "aria-current": if current { "true" },
            onclick: move |_| onchoose.call(()),
            Avatar { initial: person.initial, tone: person.tone, photo: person.photo, size: AvatarSize::Header }
            span { class: "person-text",
                span { class: "person-name", {person.title} }
                if named {
                    span { class: "person-address", {addresses} }
                }
            }
            if let Some(last) = last {
                span { class: "person-last", {last} }
            }
        }
    }
}

/// The people as buttons, or what an empty list means: nobody yet, or
/// nobody matching what was typed. While `busy` (a chat is starting) the
/// list waits.
#[component]
pub fn PeopleList(
    people: Vec<PersonRowView>,
    searching: bool,
    busy: bool,
    onchoose: EventHandler<PersonRowView>,
) -> Element {
    if people.is_empty() {
        return rsx! { NoPeople { searching } };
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

/// Instead of an empty list.
#[component]
pub fn NoPeople(searching: bool) -> Element {
    let s = use_strings();
    let text = if searching {
        s.search_no_results
    } else {
        s.no_people
    };
    rsx! { p { class: "empty", {text} } }
}
