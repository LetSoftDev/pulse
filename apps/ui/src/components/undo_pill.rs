//! What the user just did, and *Undo* for a few seconds.

use dioxus::prelude::*;

use crate::context::use_strings;

/// `text`, how long there is to take it back (`left`), and *Undo*.
#[component]
pub fn UndoPill(
    #[props(into)] text: String,
    #[props(into)] left: String,
    onundo: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "undo-pill",
            // The seconds are not read out one by one.
            span { role: "status", {text} }
            span { class: "left", "aria-hidden": "true", {left} }
            button { r#type: "button", onclick: move |_| onundo.call(()), {s.undo} }
        }
    }
}
