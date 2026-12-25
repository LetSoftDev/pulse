//! A confirmation dialog for an action that cannot be undone (removing
//! an account, deleting a message, wiping the data).

use dioxus::prelude::*;

use crate::context::use_strings;

/// A modal `alertdialog` over the whole window: `title`, `text`, an
/// optional `detail` under it and `warning` (in the danger colour), *Cancel*
/// and the button labelled `confirm` (*Remove*, *Delete*; red when
/// `danger`). `cancel` renames *Cancel*; with `href`, `confirm` is a link
/// that opens it in the browser (and still calls `onconfirm`). Focus moves to *Cancel* when it opens (the safe choice) and Escape cancels.
/// While `busy` (the action runs) both buttons wait and Escape does
/// nothing. One is shown at a time: the ids that label it are fixed.
#[component]
pub fn ConfirmDialog(
    #[props(into)] title: String,
    #[props(into)] text: String,
    #[props(default)] detail: Option<String>,
    #[props(into, default)] warning: Option<String>,
    #[props(into)] confirm: String,
    #[props(default)] cancel: Option<String>,
    #[props(default)] href: Option<String>,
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
                    if let Some(detail) = detail {
                        p { {detail} }
                    }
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
                        {cancel.unwrap_or_else(|| s.cancel.to_owned())}
                    }
                    if let Some(href) = href {
                        a { class: "btn-primary", href, onclick: move |_| onconfirm.call(()), {confirm} }
                    } else {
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
}

/// A modal `alertdialog` that only informs: `title`, `text` and one
/// button labelled `close` (*Quit*), which takes the focus. Escape does
/// nothing (what it says must be read, then the button pressed) unless
/// `escapes`. Shares the ids of [`ConfirmDialog`]: never both at once.
#[component]
pub fn InfoDialog(
    #[props(into)] title: String,
    #[props(into)] text: String,
    #[props(into)] close: String,
    #[props(default)] escapes: bool,
    onclose: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "dialog-backdrop",
            div {
                class: "dialog",
                role: "alertdialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                "aria-describedby": "dialog-text",
                onkeydown: move |event| {
                    if escapes && event.key() == Key::Escape {
                        event.prevent_default();
                        onclose.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title", {title} }
                div { id: "dialog-text", class: "dialog-text",
                    p { {text} }
                }
                div { class: "dialog-actions",
                    button {
                        r#type: "button",
                        class: "btn-primary",
                        onmounted: move |event: MountedEvent| async move {
                            let _ = event.data().set_focus(true).await;
                        },
                        onclick: move |_| onclose.call(()),
                        {close}
                    }
                }
            }
        }
    }
}
