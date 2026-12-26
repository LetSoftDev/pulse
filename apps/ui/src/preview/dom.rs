//! The `VirtualDom` the tests and the preview render.

use dioxus::prelude::*;
use pulse_core::model::{Settings, Theme};

use crate::components::AppRoot;
use crate::i18n::Language;

#[derive(Clone, Copy)]
struct Setup {
    language: Language,
    settings: Settings,
    body: fn() -> Element,
}

/// A `VirtualDom` that renders `body` inside the app's root element, in
/// `language` and `theme`, built and rebuilt (ready for
/// `dioxus_ssr::render`).
#[must_use]
pub fn dom(language: Language, theme: Theme, body: fn() -> Element) -> VirtualDom {
    let settings = Settings {
        theme,
        ..Settings::default()
    };
    dom_in_colours(language, settings, body)
}

/// [`dom`] with the theme and the accent of `settings`.
#[must_use]
pub fn dom_in_colours(language: Language, settings: Settings, body: fn() -> Element) -> VirtualDom {
    let mut dom = VirtualDom::new(Root).with_root_context(Setup {
        language,
        settings,
        body,
    });
    dom.rebuild_in_place();
    dom
}

#[allow(non_snake_case)]
fn Root() -> Element {
    let setup = use_context::<Setup>();
    use_context_provider(|| Signal::new(setup.language));
    // For the Settings screen: it shows what is chosen.
    use_context_provider(|| setup.settings);
    rsx! {
        AppRoot { settings: setup.settings, language: setup.language, {(setup.body)()} }
    }
}
