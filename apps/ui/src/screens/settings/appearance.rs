//! The *Appearance* and *Language* groups: a small conversation in the
//! chosen colours, and what chooses them (design boards `TH-Settings`).

use dioxus::prelude::*;
use pulse_core::model::{Accent, LanguageSetting, OwnMessages, Rgb, Settings};

use super::own_accent::{OwnAccentButton, OwnAccentDialog};
use crate::components::{
    NewMarker, Quote, RadioGroup, RadioOption, Segmented, SettingRow, SettingsGroup,
};
use crate::context::use_strings;
use crate::view::settings::{
    ACCENTS, DARK_THEMES, LANGUAGES, LIGHT_THEMES, SettingChange, THEMES, accent_name,
    dark_theme_name, index_of, light_theme_name,
};
use crate::view::timeline::QuoteView;

/// Light or dark, the theme of each, and the accent, ready or the user's own.
#[component]
pub(super) fn AppearanceGroup(
    settings: Settings,
    /// Whether the dialog of the user's own accent is open.
    picking: bool,
    onpicking: EventHandler<bool>,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    let light = LIGHT_THEMES
        .map(|theme| theme_tile(light_theme_name(theme, s), Some(theme.as_str()), None));
    let dark =
        DARK_THEMES.map(|theme| theme_tile(dark_theme_name(theme, s), None, Some(theme.as_str())));
    let accents = ACCENTS.map(|accent| RadioOption {
        face: rsx! { span { class: "accent-swatch", "data-accent": accent.as_str() } },
        name: Some(accent_name(accent, s)),
    });
    rsx! {
        SettingsGroup { id: "settings-appearance", title: s.appearance,
            div { class: "settings-card",
                ThemePreview {}
                SettingRow { title: s.theme_mode,
                    Segmented {
                        label: s.theme_mode,
                        options: vec![s.theme_system.to_owned(), s.theme_light.to_owned(), s.theme_dark.to_owned()],
                        selected: index_of(&THEMES, &settings.theme),
                        onselect: move |index: usize| onchange.call(SettingChange::Theme(THEMES[index])),
                    }
                }
                Picker {
                    title: s.light_theme,
                    about: s.light_theme_about,
                    class: "theme-tiles",
                    options: light.to_vec(),
                    selected: index_of(&LIGHT_THEMES, &settings.light_theme),
                    onselect: move |index: usize| onchange.call(SettingChange::LightTheme(LIGHT_THEMES[index])),
                }
                Picker {
                    title: s.dark_theme,
                    about: s.dark_theme_about,
                    class: "theme-tiles",
                    options: dark.to_vec(),
                    selected: index_of(&DARK_THEMES, &settings.dark_theme),
                    onselect: move |index: usize| onchange.call(SettingChange::DarkTheme(DARK_THEMES[index])),
                }
                Picker {
                    title: s.accent,
                    about: s.accent_about,
                    class: "accent-swatches",
                    options: accents.to_vec(),
                    selected: ACCENTS.iter().position(|accent| *accent == settings.accent),
                    onselect: move |index: usize| onchange.call(SettingChange::Accent(ACCENTS[index])),
                    OwnAccentButton {
                        own: settings.own_accent,
                        chosen: settings.accent == Accent::Own,
                        onclick: move |()| onpicking.call(true),
                    }
                }
            }
            if picking {
                OwnAccentDialog {
                    settings,
                    onapply: move |(accent, messages): (Rgb, OwnMessages)| {
                        onpicking.call(false);
                        onchange.call(SettingChange::OwnAccent(accent, messages));
                    },
                    oncancel: move |()| onpicking.call(false),
                }
            }
        }
    }
}

/// The language of the app.
#[component]
pub(super) fn LanguageGroup(
    language: LanguageSetting,
    onchange: EventHandler<SettingChange>,
) -> Element {
    let s = use_strings();
    rsx! {
        SettingsGroup { id: "settings-language", title: s.language,
            div { class: "settings-card",
                SettingRow { title: s.language,
                    Segmented {
                        label: s.language,
                        options: vec![
                            s.language_system.to_owned(),
                            s.language_english.to_owned(),
                            s.language_russian.to_owned(),
                        ],
                        selected: index_of(&LANGUAGES, &language),
                        onselect: move |index: usize| onchange.call(SettingChange::Language(LANGUAGES[index])),
                    }
                }
            }
        }
    }
}

/// A setting chosen by its look: the choices stand under its text, as wide
/// as the card. `class` is theirs; `children` come before them.
#[component]
fn Picker(
    title: &'static str,
    about: &'static str,
    class: &'static str,
    options: Vec<RadioOption>,
    selected: Option<usize>,
    onselect: EventHandler<usize>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "setting-row setting-picker",
            div { class: "setting-text",
                span { class: "setting-title", {title} }
                span { class: "setting-about", {about} }
            }
            div { class: "setting-choices",
                {children}
                RadioGroup { class, label: title, options, selected, onselect }
            }
        }
    }
}

/// A theme's name under its background with a message of each side. Its
/// attributes give the tile the theme's own colours, with the first accent.
fn theme_tile(
    name: &'static str,
    light: Option<&'static str>,
    dark: Option<&'static str>,
) -> RadioOption {
    RadioOption {
        face: rsx! {
            span {
                class: "theme-tile",
                "aria-hidden": "true",
                "data-light": light,
                "data-dark": dark,
                "data-accent": Accent::Blue.as_str(),
                span { class: "theirs" }
                span { class: "own" }
            }
            {name}
        },
        name: None,
    }
}

/// A conversation as it looks with the chosen colours: one picture for a
/// screen reader, with nothing in it to press.
#[component]
fn ThemePreview() -> Element {
    let s = use_strings();
    let question = QuoteView {
        author: s.you.to_owned(),
        text: s.preview_question.to_owned(),
    };
    rsx! {
        div { class: "theme-preview", role: "img", "aria-label": s.theme_preview,
            PreviewMessage { side: "out", text: s.preview_greeting, time: "09:18" }
            PreviewMessage { side: "in", text: s.preview_answer, time: "09:20",
                Quote { quote: question, on_accent: false }
            }
            NewMarker {}
            PreviewMessage { side: "in", text: s.preview_plan, time: "09:22" }
        }
    }
}

/// One message of a sample.
#[component]
pub(super) fn PreviewMessage(
    side: &'static str,
    text: &'static str,
    time: &'static str,
    children: Element,
) -> Element {
    rsx! {
        div { class: "message {side}",
            div { class: "bubble {side}",
                {children}
                div { class: "bubble-text", p { {text} } }
            }
            div { class: "time-line", span { {time} } }
        }
    }
}
