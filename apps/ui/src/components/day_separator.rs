//! Lines between bubbles: the day and the *New* marker.

use dioxus::prelude::*;

use crate::context::use_strings;

/// A day separator (`Today`, `Yesterday`, a weekday, a date).
#[component]
pub fn DaySeparator(#[props(into)] label: String) -> Element {
    rsx! {
        div { class: "day", role: "separator", "aria-label": "{label}", {label.clone()} }
    }
}

/// The *New* marker before the first unread message.
#[component]
pub fn NewMarker() -> Element {
    let s = use_strings();
    rsx! {
        div { class: "new-marker", role: "separator", "aria-label": s.new_marker,
            span { class: "dot", "aria-hidden": "true" }
            {s.new_marker}
        }
    }
}
