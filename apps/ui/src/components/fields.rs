//! Text fields: a labelled input with its error, and the search field.

use dioxus::prelude::*;

use super::icon::{Icon, IconName};

/// What an input holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Plain text.
    Text,
    /// An address.
    Email,
    /// A password: never shown, never autofilled into other fields.
    Password,
    /// A port number.
    Number,
}

impl FieldKind {
    const fn input_type(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Password => "password",
            Self::Number => "text",
        }
    }
}

/// A labelled field. `id` must be unique on the screen: it links the
/// error line to the input (`aria-describedby`).
#[component]
pub fn TextField(
    #[props(into)] id: String,
    #[props(into)] label: String,
    #[props(into)] value: String,
    kind: FieldKind,
    oninput: EventHandler<String>,
    #[props(into)] error: Option<String>,
    #[props(into)] hint: Option<String>,
    #[props(default)] disabled: bool,
) -> Element {
    let error_id = format!("{id}-error");
    let hint_id = format!("{id}-hint");
    let invalid = error.is_some();
    let described = match (&error, &hint) {
        (Some(_), _) => Some(error_id.clone()),
        (None, Some(_)) => Some(hint_id.clone()),
        (None, None) => None,
    };
    rsx! {
        div { class: "field",
            label { class: "field-label", r#for: "{id}", {label} }
            input {
                id: "{id}",
                class: "field-input",
                r#type: kind.input_type(),
                inputmode: if kind == FieldKind::Number { "numeric" },
                autocomplete: if kind == FieldKind::Password { "current-password" } else { "off" },
                spellcheck: "false",
                value: "{value}",
                disabled,
                "aria-invalid": if invalid { "true" },
                "aria-describedby": described,
                oninput: move |event| oninput.call(event.value()),
            }
            if let Some(error) = error {
                span { id: "{error_id}", class: "field-error", {error} }
            } else if let Some(hint) = hint {
                span { id: "{hint_id}", class: "field-hint", {hint} }
            }
        }
    }
}

/// The search field of the chat list.
#[component]
pub fn SearchField(
    #[props(into)] value: String,
    #[props(into)] label: String,
    oninput: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "search",
            Icon { name: IconName::Search, size: 20 }
            input {
                r#type: "search",
                "aria-label": "{label}",
                placeholder: "{label}",
                value: "{value}",
                spellcheck: "false",
                oninput: move |event| oninput.call(event.value()),
            }
        }
    }
}
