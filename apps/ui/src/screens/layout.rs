//! The desktop frame (P09 + P10): the list panel and the pane side by
//! side; below 860 px only one of them shows.

use dioxus::prelude::*;

/// The two-column layout. `pane_open` says which column a narrow window
/// shows.
#[component]
pub fn DesktopLayout(list: Element, pane: Element, pane_open: bool) -> Element {
    rsx! {
        div { class: "layout", "data-pane-open": if pane_open { "true" } else { "false" },
            {list}
            {pane}
        }
    }
}
