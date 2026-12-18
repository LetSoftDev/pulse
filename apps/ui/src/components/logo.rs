//! The Duo logo (Duo-1): two rounded quarter shapes and a dot.

use dioxus::prelude::*;

/// The logo, `size` pixels square. With a `label` it is an image with
/// that name; without, decorative.
#[component]
pub fn Logo(size: u32, #[props(into)] label: Option<String>) -> Element {
    let size = size.to_string();
    let decorative = label.is_none();
    rsx! {
        svg {
            class: "logo",
            role: if !decorative { "img" },
            "aria-hidden": if decorative { "true" },
            "aria-label": label,
            width: "{size}",
            height: "{size}",
            view_box: "0 0 100 100",
            path { class: "logo-a", d: "M27.5 7.5a20 20 0 0 0 0 40h20V27.5a20 20 0 0 0-20-20z" }
            path { class: "logo-b", d: "M72.5 92.5a20 20 0 0 0 0-40H52.5v20a20 20 0 0 0 20 20z" }
            circle { class: "logo-dot", cx: "72.5", cy: "27.5", r: "14" }
        }
    }
}
