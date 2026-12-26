//! The desktop frame (P09 + P10): the list panel and the pane side by
//! side.

use dioxus::prelude::*;

/// The two-column layout.
#[component]
pub fn DesktopLayout(list: Element, pane: Element) -> Element {
    rsx! {
        div { class: "layout",
            {list}
            {pane}
        }
    }
}
