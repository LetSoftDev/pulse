//! P01 Welcome: the first screen, before any account.

use dioxus::prelude::*;

use crate::components::{Logo, PrimaryButton, TextButton};
use crate::context::use_strings;

/// The welcome screen. *How your data is stored* expands a short text in
/// place; `import` is *Import from a backup* and its form; `notice` is a
/// line left by Settings (a removal that finishes at the next start).
#[component]
pub fn WelcomeScreen(
    about_open: bool,
    onconnect: EventHandler<()>,
    onabout: EventHandler<()>,
    notice: Option<String>,
    import: Element,
) -> Element {
    let s = use_strings();
    rsx! {
        main { class: "welcome",
            div { class: "welcome-logo",
                Logo { size: 232, label: s.app_name }
            }
            div { class: "welcome-text",
                h1 { class: "hero", {s.app_name} }
                p { class: "lead", {s.welcome_tagline} }
                PrimaryButton { label: s.connect_email, onclick: move |()| onconnect.call(()) }
                TextButton {
                    label: s.data_info_button,
                    expanded: Some(about_open),
                    controls: "data-info",
                    onclick: move |()| onabout.call(()),
                }
                if about_open {
                    p { id: "data-info", class: "data-info", role: "note", {s.data_info_text} }
                }
                {import}
                if let Some(notice) = notice {
                    p { class: "notice", role: "status", {notice} }
                }
            }
        }
    }
}
