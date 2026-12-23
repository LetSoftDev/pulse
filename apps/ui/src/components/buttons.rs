//! Buttons: the primary pill, round icon buttons, text buttons.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// The accent pill (*Connect email*, *Connect*).
#[component]
pub fn PrimaryButton(
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    #[props(default)] disabled: bool,
    #[props(default)] busy: bool,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn-primary",
            disabled: disabled || busy,
            "aria-busy": if busy { "true" },
            onclick: move |_| onclick.call(()),
            {label}
        }
    }
}

/// A round 44 px button with an icon. `label` is required: it is the
/// button's accessible name (`aria-label`) and its tooltip.
#[component]
pub fn IconButton(
    icon: IconName,
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    #[props(default)] accent: bool,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: if accent { "btn-icon accent" } else { "btn-icon" },
            "aria-label": "{label}",
            title: "{label}",
            disabled,
            onclick: move |_| onclick.call(()),
            Icon { name: icon }
        }
    }
}

/// The raised *Back* pill in a screen's top left corner.
#[component]
pub fn BackButton(#[props(into)] label: String, onclick: EventHandler<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn-back",
            onclick: move |_| onclick.call(()),
            Icon { name: IconName::Back, size: 22 }
            {label}
        }
    }
}

/// A text-only button (*How your data is stored*, *Try again*).
#[component]
pub fn TextButton(
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    #[props(default)] danger: bool,
    #[props(default)] disabled: bool,
    /// For a button that shows and hides something: whether it is shown
    /// (`aria-expanded`).
    #[props(default)]
    expanded: Option<bool>,
    /// The id of what it shows and hides (`aria-controls`).
    #[props(default)]
    controls: Option<&'static str>,
    /// A fuller accessible name when the label alone is ambiguous (one
    /// *Remove* per account); it must start with the label.
    #[props(into, default)]
    aria_label: Option<String>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: if danger { "btn-text danger" } else { "btn-text" },
            disabled,
            "aria-label": aria_label,
            "aria-expanded": expanded.map(|shown| if shown { "true" } else { "false" }),
            "aria-controls": controls,
            onclick: move |_| onclick.call(()),
            {label}
        }
    }
}
