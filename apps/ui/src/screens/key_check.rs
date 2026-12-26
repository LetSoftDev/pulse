//! The dialog about someone's encryption key (ADR 0028): the numbers to
//! compare, the question which of two keys is right, and a key from a file.

use dioxus::html::FileData;
use dioxus::prelude::*;
use pulse_core::model::KeyDecision;

use crate::components::{SoftButton, TextButton};
use crate::context::use_strings;
use crate::view::key_check::{KeyCheckView, KeyNumber, KnownKey};

/// A modal dialog about the key of `address`. `view` is `None` until it is
/// read; `problem` says why the last answer or file was not taken,
/// `note` what a file brought. The focus
/// moves to *Close* when it opens; Escape closes it.
#[component]
pub fn KeyCheckDialog(
    #[props(into)] address: String,
    view: Option<KeyCheckView>,
    #[props(default)] problem: Option<String>,
    #[props(default)] note: Option<&'static str>,
    #[props(default)] busy: bool,
    ondecide: EventHandler<KeyDecision>,
    onfile: EventHandler<FileData>,
    onclose: EventHandler<()>,
) -> Element {
    let s = use_strings();
    rsx! {
        div { class: "dialog-backdrop",
            div {
                class: "dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "dialog-title",
                onkeydown: move |event| {
                    if event.key() == Key::Escape {
                        event.prevent_default();
                        onclose.call(());
                    }
                },
                h2 { id: "dialog-title", class: "dialog-title", {(s.key_title)(&address)} }
                div { class: "dialog-text",
                    if let Some(view) = view {
                        KeyCheck { view, busy, ondecide }
                    }
                    if let Some(note) = note {
                        p { role: "status", {note} }
                    }
                    if let Some(problem) = problem {
                        p { class: "dialog-warning", role: "alert", {problem} }
                    }
                }
                div { class: "dialog-actions",
                    label { class: "btn-soft small key-file",
                        input {
                            r#type: "file",
                            accept: ".asc,.gpg,.pgp,.key,.txt",
                            class: "visually-hidden",
                            disabled: busy,
                            onchange: move |event| {
                                if let Some(file) = event.files().into_iter().next() {
                                    onfile.call(file);
                                }
                            },
                        }
                        {s.key_from_file}
                    }
                    button {
                        r#type: "button",
                        class: "btn-text",
                        onmounted: move |event: MountedEvent| async move {
                            let _ = event.data().set_focus(true).await;
                        },
                        onclick: move |_| onclose.call(()),
                        {s.key_close}
                    }
                }
            }
        }
    }
}

/// What there is to compare and to decide.
#[component]
fn KeyCheck(view: KeyCheckView, busy: bool, ondecide: EventHandler<KeyDecision>) -> Element {
    let s = use_strings();
    let KeyCheckView {
        own,
        known,
        offered,
    } = view;
    // Only one that is in use can be compared for good.
    let decided = offered.is_none();
    rsx! {
        if let Some(offered) = offered {
            Offered { offered, busy, ondecide }
        }
        if let Some(known) = known {
            Known { known, decided, busy, ondecide }
            Number { label: s.key_yours, number: own }
            p { class: "key-hint", {s.key_compare} }
        } else {
            p { {s.key_unknown_text} }
            Number { label: s.key_yours, number: own }
        }
    }
}

/// The question about another key that came.
#[component]
fn Offered(offered: KeyNumber, busy: bool, ondecide: EventHandler<KeyDecision>) -> Element {
    let s = use_strings();
    let (accept, keep) = (offered.fingerprint.clone(), offered.fingerprint.clone());
    rsx! {
        div { class: "key-offered",
            Number { label: s.key_new, number: offered }
            p { {s.key_new_text} }
            div { class: "key-actions",
                SoftButton {
                    label: s.key_keep,
                    disabled: busy,
                    onclick: move |()| ondecide.call(KeyDecision::Keep(keep.clone())),
                }
                SoftButton {
                    label: s.key_accept,
                    disabled: busy,
                    onclick: move |()| ondecide.call(KeyDecision::Accept(accept.clone())),
                }
            }
        }
    }
}

/// The key in use, and whether the user compared it.
#[component]
fn Known(
    known: KnownKey,
    decided: bool,
    busy: bool,
    ondecide: EventHandler<KeyDecision>,
) -> Element {
    let s = use_strings();
    let seen = known.number.fingerprint.clone();
    let verified = known.verified;
    rsx! {
        Number { label: s.key_theirs, number: known.number }
        if let Some(problem) = known.problem {
            p { class: "dialog-warning", {problem} }
        } else if decided {
            div { class: "key-actions",
                if verified {
                    span { role: "status", {s.key_verified} }
                    TextButton {
                        label: s.key_take_back,
                        disabled: busy,
                        onclick: move |()| ondecide.call(KeyDecision::NotVerified(seen.clone())),
                    }
                } else {
                    SoftButton {
                        label: s.key_matches,
                        disabled: busy,
                        onclick: move |()| ondecide.call(KeyDecision::Verified(seen.clone())),
                    }
                }
            }
        }
    }
}

/// A key's number under its label.
#[component]
fn Number(label: &'static str, number: KeyNumber) -> Element {
    rsx! {
        div {
            span { class: "key-label", {label} }
            p { class: "fingerprint", {number.shown} }
        }
    }
}
