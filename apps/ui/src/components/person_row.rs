//! A person in a list (People, P11 *New chat*).

use dioxus::prelude::*;

use super::avatar::{Avatar, AvatarSize};
use crate::view::people::PersonRowView;

/// A button with the person's avatar, name and address; `onchoose` when
/// it is pressed. A person with no name shows the address once.
#[component]
pub fn PersonRow(person: PersonRowView, onchoose: EventHandler<()>) -> Element {
    rsx! {
        button { r#type: "button", class: "person-row", onclick: move |_| onchoose.call(()),
            Avatar { initial: person.initial, tone: person.tone, size: AvatarSize::Row }
            span { class: "person-text",
                span { class: "person-name", {person.title} }
                if person.name.is_some() {
                    span { class: "person-address", {person.address} }
                }
            }
        }
    }
}
