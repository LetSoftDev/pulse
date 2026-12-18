//! An on/off switch: a real checkbox with `role="switch"`, inside the
//! label that names it.

use dioxus::prelude::*;

/// The switch: `checked` is its state; `onchange` gets the new one.
#[component]
pub fn Switch(
    #[props(into)] label: String,
    checked: bool,
    onchange: EventHandler<bool>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        label { class: "switch",
            span { class: "switch-label", {label} }
            input {
                r#type: "checkbox",
                role: "switch",
                checked,
                disabled,
                onchange: move |event| onchange.call(event.checked()),
            }
        }
    }
}
