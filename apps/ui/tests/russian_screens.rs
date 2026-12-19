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
        let html = without_frame_documents(&html);
        let found: Vec<_> = english
            .iter()
            .filter(|(_, text)| html.contains(*text))
            .collect();
        assert!(found.is_empty(), "{name}: {found:?}");
        assert!(html.contains(r#"lang="ru""#), "{name}");
    }
}

/// `html` without the `srcdoc` of an original's frame: that is the mail
/// (and its `Content-Security-Policy`), not the app's copy.
fn without_frame_documents(html: &str) -> String {
    let mut kept = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, after)) = rest.split_once(r#"srcdoc=""#) {
        kept.push_str(before);
        rest = after.split_once('"').map_or("", |(_, tail)| tail);
    }
    kept.push_str(rest);
    kept
}

#[test]
fn frame_documents_are_skipped() {
    assert_eq!(
        without_frame_documents(r#"<p>Назад</p><iframe srcdoc="Back &#60;b&#62;" title="x">"#),
        r#"<p>Назад</p><iframe  title="x">"#
    );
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
