//! No hard-coded English in the screens: every screen rendered in Russian
//! contains no English table text (docs/ENGINEERING.md §8).

use pulse_core::model::Theme;
use pulse_ui::i18n::{EN, Language, RU};
use pulse_ui::preview::{dom, gallery::SCREENS};

#[test]
fn no_english_copy_in_russian_screens() {
    let english: Vec<(&str, &str)> = EN
        .texts()
        .into_iter()
        .zip(RU.texts())
        .filter(|((_, en), (_, ru))| en != ru && en.chars().count() >= 4)
        .map(|((key, en), _)| (key, en))
        .collect();
    for (name, body) in SCREENS {
        let html = dioxus_ssr::render(&dom(Language::Russian, Theme::Dark, *body));
        let found: Vec<_> = english
            .iter()
            .filter(|(_, text)| html.contains(*text))
            .collect();
        assert!(found.is_empty(), "{name}: {found:?}");
        assert!(html.contains(r#"lang="ru""#), "{name}");
    }
}

#[test]
fn every_screen_renders_in_both_languages_and_themes() {
    for (name, body) in SCREENS {
        for language in [Language::English, Language::Russian] {
            for theme in [Theme::Light, Theme::Dark, Theme::System] {
                let html = dioxus_ssr::render(&dom(language, theme, *body));
                assert!(html.len() > 200, "{name} {language:?} {theme:?}");
            }
        }
    }
}
