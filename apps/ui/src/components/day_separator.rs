//! Lines between bubbles: the day, the *New* marker, the subject and the
//! address.

use dioxus::prelude::*;

use crate::context::use_strings;

/// A day separator (`Today`, `Yesterday`, a weekday, a date).
#[component]
pub fn DaySeparator(#[props(into)] label: String) -> Element {
    rsx! {
        div { class: "day", role: "separator", "aria-label": "{label}", {label.clone()} }
    }
}

/// The subject, over the message where it changes. A long one is cut; the
/// pointer shows it whole.
#[component]
pub fn SubjectLine(#[props(into)] subject: String) -> Element {
    let s = use_strings();
    rsx! {
        div {
            class: "subject",
            role: "separator",
            "aria-label": (s.subject_line)(&subject),
            title: "{subject}",
            dir: "auto",
            {subject.clone()}
        }
    }
}

/// Which address of the person the messages from here on are from or to.
#[component]
pub fn AddressLine(#[props(into)] address: String) -> Element {
    let s = use_strings();
    rsx! {
        div {
            class: "address-line",
            role: "separator",
            "aria-label": (s.address_line)(&address),
            title: "{address}",
            {address.clone()}
        }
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
