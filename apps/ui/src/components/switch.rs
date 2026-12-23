//! An on/off switch: a real checkbox with `role="switch"`, inside the
//! label that names it.

use dioxus::prelude::*;

/// The switch as a row of a settings card: `checked` is its state, `note`
/// a line under the label; `onchange` gets the new state.
#[component]
pub fn Switch(
    #[props(into)] label: String,
    #[props(into)] note: Option<&'static str>,
    checked: bool,
    onchange: EventHandler<bool>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        label { class: "setting-row switch",
            span { class: "setting-text",
                span { class: "setting-title", {label} }
                if let Some(note) = note {
                    span { class: "setting-about", {note} }
                }
            }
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
