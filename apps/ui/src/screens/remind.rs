//! The dialog that asks when a chat comes back (ADR 0021).

use dioxus::prelude::*;
use pulse_core::Timestamp;

use crate::components::{FieldKind, TextButton, TextField};
use crate::context::use_strings;
use crate::view::remind::RemindView;

/// A modal dialog: one button per offered time, a day of the user's
/// choice, *Cancel*. The focus moves to the first time when it opens;
/// Escape cancels.
#[component]
pub fn RemindDialog(
    view: RemindView,
    onchoose: EventHandler<Timestamp>,
    onday: EventHandler<String>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    let picked = view.day.choice;
    let at = picked.as_ref().map(|(at, _)| *at);
    rsx! {
        div { class: "dialog-backdrop",
            div {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                "aria-describedby": "dialog-text",
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        event.prevent_default();
                        oncancel.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title", {view.title} }
                div { class: "remind-choices",
                    for (index , choice) in view.choices.into_iter().enumerate() {
                        button {
                            key: "{choice.label}",
                            r#type: "button",
                            class: "remind-choice",
                            onmounted: move |event: MountedEvent| async move {
                                if index == 0 {
                                    let _ = event.data().set_focus(true).await;
                                }
                            },
                            onclick: move |_| onchoose.call(choice.at),
                            span { {choice.label} }
                            span { class: "when", {choice.when} }
                        }
                    }
                }
                form {
                    class: "remind-day",
                    onsubmit: move |event| {
                        event.prevent_default();
                        if let Some(at) = at {
                            onchoose.call(at);
                        }
                    },
                    TextField {
                        id: "remind-day",
                        label: s.remind_pick_day,
                        value: view.day.value,
                        kind: FieldKind::Date,
                        error: view.day.error.map(str::to_owned),
                        hint: picked.map(|(_, when)| when),
                        oninput: onday,
                    }
                    button { r#type: "submit", class: "btn-soft", disabled: at.is_none(), {s.remind_set} }
                }
                p { id: "dialog-text", class: "remind-note", {s.remind_note} }
                div { class: "dialog-actions",
                    TextButton { label: s.cancel, onclick: move |()| oncancel.call(()) }
                }
            }
        }
    }
}
