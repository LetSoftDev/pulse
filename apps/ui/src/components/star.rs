//! The star the user puts on a message (ADR 0040).

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// The star next to the time of a message that has one.
#[component]
pub(super) fn Star() -> Element {
    let s = use_strings();
    rsx! {
        span { class: "star", title: s.starred,
            Icon { name: IconName::Star, size: 14 }
            span { class: "visually-hidden", {s.starred} }
        }
    }
}

/// Next to a search field: only starred messages are looked for while it is
/// `pressed`.
#[component]
pub fn StarredToggle(pressed: bool, ontoggle: EventHandler<bool>) -> Element {
    let s = use_strings();
    rsx! {
        button {
            r#type: "button",
            class: "filter-toggle starred-toggle",
            "aria-label": s.only_starred,
            title: s.only_starred,
            "aria-pressed": if pressed { "true" } else { "false" },
            onclick: move |_| ontoggle.call(!pressed),
            Icon { name: IconName::Star, size: 20 }
        }
    }
}
