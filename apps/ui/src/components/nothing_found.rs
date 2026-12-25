//! In place of the results of a search that found nothing.

use dioxus::prelude::*;

use crate::context::use_strings;

/// *Nothing found*, and where Pulse looked.
#[component]
pub fn NothingFound() -> Element {
    let s = use_strings();
    rsx! {
        p { class: "empty", {s.search_no_results} }
        p { class: "empty-note", {s.search_note} }
    }
}
