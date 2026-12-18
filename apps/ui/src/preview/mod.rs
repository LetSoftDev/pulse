//! Rendering without a window: the tests and `cargo xtask preview` build
//! a `VirtualDom` here and render it to HTML with `dioxus-ssr`. The
//! fixtures are synthetic (ENGINEERING §5): made-up names and
//! `*.example` addresses.

pub mod fixtures;
pub mod gallery;

use dioxus::prelude::*;
use pulse_core::model::Theme;

use crate::i18n::Language;
use crate::style::theme_attr;

#[derive(Clone, Copy)]
struct Setup {
    language: Language,
    theme: Theme,
    body: fn() -> Element,
}

/// A `VirtualDom` that renders `body` inside the app's root element, in
/// `language` and `theme`, built and rebuilt (ready for
/// `dioxus_ssr::render`).
#[must_use]
pub fn dom(language: Language, theme: Theme, body: fn() -> Element) -> VirtualDom {
    let mut dom = VirtualDom::new(Root).with_root_context(Setup {
        language,
        theme,
        body,
    });
    dom.rebuild_in_place();
    dom
}

#[allow(non_snake_case)]
fn Root() -> Element {
    let setup = use_context::<Setup>();
    use_context_provider(|| Signal::new(setup.language));
    rsx! {
        div {
            class: "app",
            "data-theme": theme_attr(setup.theme),
            lang: setup.language.tag(),
            {(setup.body)()}
        }
    }
}
