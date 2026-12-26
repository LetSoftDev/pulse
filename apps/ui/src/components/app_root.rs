//! The root element of the window: its language and the user's colours.

use dioxus::prelude::*;
use pulse_core::model::Settings;

use crate::i18n::Language;

/// The element everything is in. Its attributes choose the colours: see the
/// top of `assets/tokens.css`.
#[component]
pub fn AppRoot(settings: Settings, language: Language, children: Element) -> Element {
    rsx! {
        div {
            class: "app",
            lang: language.tag(),
            "data-theme": settings.theme.as_str(),
            "data-light": settings.light_theme.as_str(),
            "data-dark": settings.dark_theme.as_str(),
            "data-accent": settings.accent.as_str(),
            {children}
        }
    }
}
