//! A drop-down list: a real `select` inside the label that names it.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// The list: `options` are the labels, `selected` the chosen index;
/// `onselect` gets the index the user picks.
#[component]
pub fn Select(
    #[props(into)] label: String,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        label { class: "field",
            span { class: "field-label", {label} }
            span { class: "select",
                select {
                    disabled,
                    onchange: move |event| {
                        if let Ok(index) = event.value().parse::<usize>() {
                            onselect.call(index);
                        }
                    },
                    for (index, option) in options.into_iter().enumerate() {
                        option { key: "{index}", value: "{index}", selected: index == selected, {option} }
                    }
                }
                Icon { name: IconName::Down, size: 22 }
            }
        }
    }
}
