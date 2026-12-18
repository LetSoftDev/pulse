//! A segmented switch (plan U20): one choice of a few, as radio buttons.

use dioxus::prelude::*;

/// The switch: `options` are the labels, `selected` the chosen index.
#[component]
pub fn Segmented(
    #[props(into)] label: String,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
) -> Element {
    rsx! {
        div { class: "segmented", role: "radiogroup", "aria-label": "{label}",
            for (index, option) in options.into_iter().enumerate() {
                button {
                    key: "{index}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": if index == selected { "true" } else { "false" },
                    tabindex: if index == selected { "0" } else { "-1" },
                    onclick: move |_| onselect.call(index),
                    {option}
                }
            }
        }
    }
}
