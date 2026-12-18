//! A confirmation dialog for an action that cannot be undone (removing
//! an account, deleting a message, wiping the data).

use dioxus::prelude::*;

use crate::context::use_strings;

/// A modal `alertdialog` over the whole window: `title`, `text`, an
/// optional `warning` (in the danger colour), *Cancel* and the button
/// labelled `confirm` (*Remove*, *Delete*; red when `danger`). Focus
/// moves to *Cancel* when it opens (the safe choice) and Escape cancels.
/// While `busy` (the action runs) both buttons wait and Escape does
/// nothing. One is shown at a time: the ids that label it are fixed.
#[component]
pub fn ConfirmDialog(
    #[props(into)] title: String,
    #[props(into)] text: String,
    #[props(into, default)] warning: Option<String>,
    #[props(into)] confirm: String,
    #[props(default)] danger: bool,
    #[props(default)] busy: bool,
    onconfirm: EventHandler<()>,
    oncancel: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "dialog-backdrop",
            div {
                class: "dialog",
                role: "alertdialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                "aria-describedby": "dialog-text",
                onkeydown: move |event| {
                    if event.key() == Key::Escape && !busy {
                        event.prevent_default();
                        oncancel.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title", {title} }
                div { id: "dialog-text", class: "dialog-text",
                    p { {text} }
                    if let Some(warning) = warning {
                        p { class: "dialog-warning", {warning} }
                    }
                }
                div { class: "dialog-actions",
                    button {
                        r#type: "button",
                        class: "btn-text",
                        disabled: busy,
                        onmounted: move |event: MountedEvent| async move {
                            let _ = event.data().set_focus(true).await;
                        },
                        onclick: move |_| oncancel.call(()),
                        {s.cancel}
                    }
                    button {
                        r#type: "button",
                        class: if danger { "btn-primary danger" } else { "btn-primary" },
                        disabled: busy,
                        "aria-busy": if busy { "true" },
                        onclick: move |_| onconfirm.call(()),
                        {confirm}
                    }
                }
            }
        }
    }
}
