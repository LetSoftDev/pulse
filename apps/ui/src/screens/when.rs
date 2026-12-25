//! The dialog that asks for a moment: when a chat comes back (ADR 0021),
//! when a message goes out (ADR 0022).

use dioxus::prelude::*;
use pulse_core::Timestamp;

use crate::components::{FieldKind, TextButton, TextField};
use crate::context::use_strings;
use crate::view::when::WhenView;

/// A modal dialog: one button per offered time, a day of the user's
/// choice (with a time, if the view has one), *Cancel*. The focus moves to the first time when it opens;
/// Escape cancels.
#[component]
pub fn WhenDialog(
    view: WhenView,
    onchoose: EventHandler<Timestamp>,
    onday: EventHandler<String>,
    #[props(default)] ontime: EventHandler<String>,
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
                div { class: "when-choices",
                    for (index , choice) in view.choices.into_iter().enumerate() {
                        button {
                            key: "{choice.label}",
                            r#type: "button",
                            class: "when-choice",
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
                    class: "when-day",
                    onsubmit: move |event| {
                        event.prevent_default();
                        if let Some(at) = at {
                            onchoose.call(at);
                        }
                    },
                    div { class: "when-fields",
                        TextField {
                            id: "when-day",
                            label: s.when_pick_day,
                            value: view.day.value,
                            kind: FieldKind::Date,
                            error: view.day.error.map(str::to_owned),
                            hint: picked.map(|(_, when)| when),
                            oninput: onday,
                        }
                        if let Some(time) = view.day.time {
                            TextField {
                                id: "when-time",
                                label: s.when_pick_time,
                                value: time,
                                kind: FieldKind::Time,
                                oninput: ontime,
                            }
                        }
                    }
                    button { r#type: "submit", class: "btn-soft", disabled: at.is_none(), {view.confirm} }
                }
                p { id: "dialog-text", class: "when-note", {view.note} }
                div { class: "dialog-actions",
                    TextButton { label: s.cancel, onclick: move |()| oncancel.call(()) }
                }
            }
        }
    }
}
