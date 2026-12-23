//! Settings as cards of rows: a titled group, and a row with a title, a
//! line under it and a control on the right.

use dioxus::prelude::*;

/// A titled group. `id` must be unique on the screen: it links the
/// heading to the section. `note` explains the whole card, below it.
/// The children are a `settings-card`.
#[component]
pub fn SettingsGroup(
    id: &'static str,
    title: &'static str,
    #[props(into)] note: Option<String>,
    children: Element,
) -> Element {
    rsx! {
        section { class: "settings-group", "aria-labelledby": id,
            h3 { id, {title} }
            {children}
            if let Some(note) = note {
                p { class: "settings-note", {note} }
            }
        }
    }
}

/// A row of a card: `title`, `note` under it, and its control (the
/// children) at the end; the control moves below when they do not fit.
#[component]
pub fn SettingRow(
    title: &'static str,
    #[props(into)] note: Option<&'static str>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "setting-row",
            div { class: "setting-text",
                span { class: "setting-title", {title} }
                if let Some(note) = note {
                    span { class: "setting-about", {note} }
                }
            }
            {children}
        }
    }
}
