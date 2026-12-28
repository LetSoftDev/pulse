//! The *Appearance* group and the picker of the user's own accent, rendered
//! to HTML.

use dioxus::prelude::*;
use pulse_core::model::{Accent, Rgb, Settings};

use super::tests::gallery;
use crate::i18n::{EN, Language};
use crate::preview::dom_in_colours;
use crate::preview::gallery::SCREENS;
use crate::view::settings::ACCENTS;

#[test]
fn settings_offers_every_theme_and_accent() {
    let html = gallery("settings");
    for name in [
        EN.theme_mode,
        EN.theme_classic,
        EN.theme_mono,
        EN.theme_sky,
        EN.theme_graphite,
        EN.theme_midnight,
        EN.theme_ink,
    ] {
        assert!(html.contains(name), "{name}");
    }
    // A swatch shows no words, so its button has a name.
    for name in [
        EN.accent_own,
        EN.accent_blue,
        EN.accent_lime,
        EN.accent_graphite,
    ] {
        assert!(html.contains(&format!(r#"aria-label="{name}""#)), "{name}");
    }
    assert!(
        html.contains(EN.preview_greeting),
        "the sample conversation"
    );
}

/// The own colour is not one of the ready ones, but Tab still gets there.
#[test]
fn an_own_accent_is_marked_on_its_circle_only() {
    fn settings() -> Element {
        let (_, body) = SCREENS
            .iter()
            .find(|(name, _)| *name == "settings")
            .unwrap();
        body()
    }
    let chosen = Settings {
        accent: Accent::Own,
        ..Settings::default()
    };
    let html = dioxus_ssr::render(&dom_in_colours(Language::English, chosen, settings));
    let circle = html
        .split("<button")
        .find(|b| b.contains("own-accent-button"));
    assert!(circle.unwrap().contains(r#"aria-current="true""#));
    let ready = html.split("accent-swatches").nth(1).unwrap_or_default();
    let ready: Vec<_> = ready.split("<button").skip(1).take(ACCENTS.len()).collect();
    assert!(ready.iter().all(|b| b.contains(r#"aria-checked="false""#)));
    let stops = ready.iter().filter(|b| b.contains(r#"tabindex="0""#));
    assert_eq!(stops.count(), 1);
}

#[test]
fn the_picker_shows_the_colour_in_the_light_and_in_the_dark() {
    let html = gallery("settings-own-accent");
    let dialog = html.split(r#"role="dialog""#).nth(1).unwrap_or_default();
    let own = Rgb::new(0x24, 0x81, 0xCC);
    assert!(dialog.contains(&format!(r#"value="{own}""#)), "{dialog}");
    for theme in ["light", "dark"] {
        assert!(
            dialog.contains(&format!(r#"data-theme="{theme}""#)),
            "{theme}"
        );
    }
    for name in [EN.colour_hue, EN.colour_saturation, EN.colour_brightness] {
        assert!(
            dialog.contains(&format!(r#"aria-label="{name}""#)),
            "{name}"
        );
    }
}

#[test]
fn a_gradient_has_two_colours_to_choose_from() {
    let html = gallery("settings-own-messages");
    let dialog = html.split(r#"role="dialog""#).nth(1).unwrap_or_default();
    for name in [EN.first_colour, EN.second_colour, EN.remove_colour] {
        assert!(
            dialog.contains(&format!(r#"aria-label="{name}""#)),
            "{name}"
        );
    }
    assert!(dialog.contains(EN.reset_colour));
    assert!(dialog.contains(r#"data-messages="dark-text""#));
    // The accent has one colour, and none can be added to it.
    let accent = gallery("settings-own-accent");
    for name in [EN.first_colour, EN.add_colour, EN.reset_colour] {
        assert!(!accent.contains(name), "{name}");
    }
}
