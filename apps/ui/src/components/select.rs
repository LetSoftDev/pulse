//! Drop-down lists: a real `select`, as a form field under its label or
//! as a pill at the end of a settings row.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// A form field: `options` are the labels, `selected` the chosen index;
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
                Options { options, selected, onselect, disabled }
                Icon { name: IconName::Down, size: 22 }
            }
        }
    }
}

/// The pill of a settings row, as wide as its longest option. The row
/// shows the title, so `label` is only the accessible name.
#[component]
pub fn PillSelect(
    #[props(into)] label: String,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        span { class: "pill-select",
            Options { label, options, selected, onselect, disabled }
            Icon { name: IconName::Down, size: 18 }
        }
    }
}

/// The `select` itself.
#[component]
fn Options(
    label: Option<String>,
    options: Vec<String>,
    selected: usize,
    onselect: EventHandler<usize>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        select {
            "aria-label": label,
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
    }
}
