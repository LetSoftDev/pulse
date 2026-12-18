//! What every component may read from context: the language and whether
//! the window has focus.

use dioxus::prelude::*;

use crate::i18n::{Language, Strings};

/// The strings of the current language. The app root provides the
/// language as a `Signal<Language>`, so a change re-renders every reader.
#[must_use]
pub fn use_strings() -> &'static Strings {
    use_language().strings()
}

/// The current language.
#[must_use]
pub fn use_language() -> Language {
    try_use_context::<Signal<Language>>().map_or(Language::English, |language| language())
}

/// Whether the window has focus; the client keeps it current (plan I5).
/// Tests and the preview have no window: focused.
#[derive(Clone, Copy)]
pub struct WindowFocus(pub Signal<bool>);

/// The window-focus signal, if there is a window.
#[must_use]
pub fn use_window_focus() -> Option<Signal<bool>> {
    try_use_context::<WindowFocus>().map(|WindowFocus(focused)| focused)
}
