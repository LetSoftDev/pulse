//! Text fields: a labelled input with its error, and the search field.

use std::rc::Rc;

use dioxus::prelude::*;

use super::icon::{Icon, IconName};
use crate::context::use_strings;

/// What an input holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Plain text.
    Text,
    /// An address.
    Email,
    /// A password: never shown, never autofilled into other fields.
    Password,
    /// A password being chosen (an export's passphrase): password
    /// managers offer to generate and save one instead of filling in.
    NewPassword,
    /// A port number.
    Number,
    /// A day, as `2026-12-29`; the system's calendar picks it.
    Date,
    /// A time of day, as `09:00`.
    Time,
}

impl FieldKind {
    const fn input_type(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Password | Self::NewPassword => "password",
            Self::Number => "text",
            Self::Date => "date",
            Self::Time => "time",
        }
    }

    const fn autocomplete(self) -> &'static str {
        match self {
            Self::Password => "current-password",
            Self::NewPassword => "new-password",
            Self::Text | Self::Email | Self::Number | Self::Date | Self::Time => "off",
        }
    }
}

/// A labelled field. `id` must be unique on the screen: it links the
/// error line to the input (`aria-describedby`). `optional` says so next
/// to the label; `announce` reads the error out as it appears (one that
/// comes later than the click). `autofocus` as in [`SearchField`].
#[component]
pub fn TextField(
    #[props(into)] id: String,
    #[props(into)] label: String,
    #[props(into)] value: String,
    kind: FieldKind,
    oninput: EventHandler<String>,
    #[props(into)] error: Option<String>,
    #[props(into)] hint: Option<String>,
    #[props(into)] placeholder: Option<String>,
    #[props(default)] optional: bool,
    #[props(default)] announce: bool,
    #[props(default)] disabled: bool,
    #[props(default)] autofocus: bool,
) -> Element {
    let s = use_strings();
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
            label { class: "field-label", r#for: "{id}",
                {label}
                if optional {
                    " "
                    span { class: "field-optional", {s.optional} }
                }
            }
            input {
                id: "{id}",
                class: "field-input",
                r#type: kind.input_type(),
                inputmode: if kind == FieldKind::Number { "numeric" },
                autocomplete: kind.autocomplete(),
                spellcheck: "false",
                value: "{value}",
                placeholder,
                disabled,
                "aria-invalid": if invalid { "true" },
                "aria-describedby": described,
                onmounted: move |event: MountedEvent| async move {
                    if autofocus {
                        let _ = event.data().set_focus(true).await;
                    }
                },
                oninput: move |event| oninput.call(event.value()),
            }
            if let Some(error) = error {
                span { id: "{error_id}", class: "field-error", role: if announce { "alert" },
                    Icon { name: IconName::Alert, size: 20 }
                    span { {error} }
                }
            } else if let Some(hint) = hint {
                span { id: "{hint_id}", class: "field-hint", {hint} }
            }
        }
    }
}

/// A labelled field of several lines. `id` must be unique on the screen;
/// `onmounted` hands out the input, for moving the focus to it.
#[component]
pub fn TextArea(
    #[props(into)] id: String,
    #[props(into)] label: String,
    #[props(into)] value: String,
    #[props(default)] disabled: bool,
    #[props(default)] onmounted: EventHandler<MountedEvent>,
    oninput: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "field",
            label { class: "field-label", r#for: "{id}", {label} }
            textarea {
                id: "{id}",
                class: "field-input field-area",
                rows: "3",
                value: "{value}",
                disabled,
                onmounted: move |event| onmounted.call(event),
                oninput: move |event| oninput.call(event.value()),
            }
        }
    }
}

/// A search field (the chat list's, the one inside a chat). `autofocus`:
/// it takes the focus when it appears (focused from `onmounted`: WebKit
/// honours the `autofocus` attribute only on the page's first load). Each
/// change of `focus` moves the focus there again.
#[component]
pub fn SearchField(
    #[props(into)] value: String,
    #[props(into)] label: String,
    #[props(default)] autofocus: bool,
    #[props(default)] focus: u64,
    oninput: EventHandler<String>,
) -> Element {
    let mut field = use_signal(|| None::<Rc<MountedData>>);
    let at_first = use_hook(|| focus);
    use_effect(use_reactive!(|focus| {
        if focus != at_first {
            take_focus(field.peek().clone());
        }
    }));
    rsx! {
        div { class: "search",
            Icon { name: IconName::Search, size: 20 }
            input {
                r#type: "search",
                "aria-label": "{label}",
                placeholder: "{label}",
                value: "{value}",
                spellcheck: "false",
                onmounted: move |event: MountedEvent| {
                    field.set(Some(event.data()));
                    if autofocus {
                        take_focus(Some(event.data()));
                    }
                },
                oninput: move |event| oninput.call(event.value()),
            }
        }
    }
}

/// Moves the keyboard focus to `field`, once it is on the page.
fn take_focus(field: Option<Rc<MountedData>>) {
    if let Some(field) = field {
        spawn(async move {
            let _ = field.set_focus(true).await;
        });
    }
}
