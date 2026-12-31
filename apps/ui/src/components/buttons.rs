//! Buttons: the primary pill, round icon buttons, text buttons.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// The accent pill (*Connect email*, *Connect*). `focused`: it takes the
/// keyboard focus when it comes up.
#[component]
pub fn PrimaryButton(
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    #[props(default)] disabled: bool,
    #[props(default)] busy: bool,
    #[props(default)] focused: bool,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn-primary",
            onmounted: move |event: MountedEvent| async move {
                if focused {
                    let _ = event.data().set_focus(true).await;
                }
            },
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

/// A text-only button (*Cancel*, *Try again*).
#[component]
pub fn TextButton(
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn-text",
            disabled,
            onclick: move |_| onclick.call(()),
            {label}
        }
    }
}

/// A small grey pill (*Export…*, *Remove*): an action at the end of a
/// row. `danger` colours one that deletes something.
#[component]
pub fn SoftButton(
    #[props(into)] label: String,
    onclick: EventHandler<()>,
    icon: Option<IconName>,
    #[props(default)] danger: bool,
    #[props(default)] disabled: bool,
    /// For a button that shows and hides something: whether it is shown
    /// (`aria-expanded`).
    #[props(into)]
    expanded: Option<bool>,
    /// The id of what it shows and hides (`aria-controls`).
    #[props(into)]
    controls: Option<&'static str>,
    /// A fuller accessible name when the label alone is ambiguous; it
    /// must start with the label.
    #[props(into)]
    aria_label: Option<String>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "btn-soft small",
            class: if danger { "danger" },
            disabled,
            "aria-label": aria_label,
            "aria-expanded": expanded.map(|shown| if shown { "true" } else { "false" }),
            "aria-controls": controls,
            onclick: move |_| onclick.call(()),
            if let Some(name) = icon {
                Icon { name, size: 18 }
            }
            {label}
        }
    }
}
