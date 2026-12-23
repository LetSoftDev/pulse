//! P01 Welcome: the first screen, before any account.

use dioxus::prelude::*;

use super::import::{ImportFields, ImportInput};
use crate::components::{Icon, IconName, Logo, PrimaryButton};
use crate::context::use_strings;
use crate::view::export::ImportForm;

/// The welcome screen. *How your data is stored* expands a short text in
/// place, *Import from a backup* its form; `notice` is a line left by
/// Settings (a removal that finishes at the next start).
#[component]
pub fn WelcomeScreen(
    about_open: bool,
    onconnect: EventHandler<()>,
    onabout: EventHandler<()>,
    notice: Option<String>,
    import: ImportForm,
    onimport: EventHandler<ImportInput>,
) -> Element {
    let s = use_strings();
    let (import_open, busy) = (import.open, import.busy);
    rsx! {
        div { class: "welcome",
            header { class: "welcome-brand",
                Logo { size: 40 }
                span { {s.app_name} }
            }
            main { class: "welcome-main",
                div { class: "welcome-text",
                    h1 { class: "welcome-title", {s.welcome_title} }
                    p { class: "welcome-lead", {s.welcome_tagline} }
                    div { class: "welcome-actions",
                        PrimaryButton { label: s.connect_email, onclick: move |()| onconnect.call(()) }
                        button {
                            r#type: "button",
                            class: "btn-raised",
                            disabled: busy,
                            "aria-expanded": if import_open { "true" } else { "false" },
                            "aria-controls": "import-form",
                            onclick: move |_| onimport.call(ImportInput::Toggle),
                            {s.import_open}
                        }
                    }
                    if import_open {
                        ImportFields { import, onimport }
                    }
                    if let Some(notice) = notice {
                        p { class: "notice", role: "status", {notice} }
                    }
                }
                Example {}
            }
            footer { class: "welcome-footer",
                button {
                    r#type: "button",
                    class: "welcome-about",
                    "aria-expanded": if about_open { "true" } else { "false" },
                    "aria-controls": "data-info",
                    onclick: move |_| onabout.call(()),
                    Icon { name: IconName::Lock, size: 18 }
                    span { {s.data_info_button} }
                }
                if about_open {
                    p { id: "data-info", class: "data-info", role: "note", {s.data_info_text} }
                }
            }
        }
    }
}

/// A picture of a chat, to show what Pulse makes of email. One image to a
/// screen reader: its messages are not the user's.
#[component]
fn Example() -> Element {
    let s = use_strings();
    rsx! {
        div { class: "welcome-example", role: "img", "aria-label": s.welcome_example,
            ExampleMessage { text: s.welcome_example_photos, meta: s.welcome_example_photos_from }
            ExampleMessage { text: s.welcome_example_friday, meta: s.welcome_example_friday_sent, outgoing: true }
            span { class: "new-marker",
                span { class: "dot" }
                {s.new_marker}
            }
            ExampleMessage { text: s.welcome_example_works, meta: s.welcome_example_works_from }
        }
    }
}

/// A message of the example, drawn like a chat bubble.
#[component]
fn ExampleMessage(
    text: &'static str,
    meta: &'static str,
    #[props(default)] outgoing: bool,
) -> Element {
    let side = if outgoing { "out" } else { "in" };
    rsx! {
        div { class: "message {side}",
            div { class: "bubble {side}",
                div { class: "bubble-text", p { {text} } }
            }
            span { class: "time-line", {meta} }
        }
    }
}
