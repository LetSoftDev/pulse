//! The shades of the user's own accent (ADR 0026). The user picks one
//! colour; what is filled with it and what is written in it must be readable
//! in every theme, so each use gets the nearest shade that is.
//! `tests/theme_contrast.rs` measures them on the real themes.

use pulse_core::model::{Accent, Rgb};

/// How bright the surfaces of `assets/tokens.css` are that are hardest to
/// write on (WCAG relative luminance), light and dark.
const DARKEST_LIGHT_SURFACE: f64 = 0.8397;
const LIGHTEST_DARK_SURFACE: f64 = 0.0149;

/// The contrast of text: 4.5 and a little for rounding to 8 bits.
const READABLE: f64 = 4.6;

/// A colour with less contrast to white than this gets dark text. With more,
/// it is darkened a little if need be, and its text is white.
const WHITE_TEXT: f64 = 3.0;

/// How much a message stands out from a light and from a dark surface.
const ON_LIGHT: f64 = 1.8;
const ON_DARK: f64 = 2.3;

/// What puts an accent on an element: its `data-accent`, and for the own
/// colour the `style` with its shades.
#[must_use]
pub fn accent_look(accent: Accent, own: Rgb) -> (&'static str, Option<String>) {
    if accent != Accent::Own {
        return (accent.as_str(), None);
    }
    let shades = Shades::of(own);
    let name = if shades.dark_text { "own-pale" } else { "own" };
    let style = format!(
        "--pick: {}; --pick-dark: {}; --pick-text: {}; --pick-text-dark: {}",
        shades.fill, shades.fill_dark, shades.text, shades.text_dark
    );
    (name, Some(style))
}

/// The `--pick-…` tokens computed from a colour.
struct Shades {
    /// Filled while the app is light, and while it is dark.
    fill: Rgb,
    fill_dark: Rgb,
    /// Written while the app is light, and while it is dark.
    text: Rgb,
    text_dark: Rgb,
    /// Whether the text on the fill is dark.
    dark_text: bool,
}

impl Shades {
    fn of(colour: Rgb) -> Self {
        let linear = Linear::from(colour);
        let dark_text = linear.luminance() > below(1.0, WHITE_TEXT);
        let fill = if dark_text {
            linear.at_most(below(1.0, ON_LIGHT))
        } else {
            linear.at_most(below(1.0, READABLE))
        };
        // Dark text can be read on the paler original too.
        let on_dark = if dark_text { linear } else { fill };
        Self {
            fill: fill.into(),
            fill_dark: on_dark
                .at_least(above(LIGHTEST_DARK_SURFACE, ON_DARK))
                .into(),
            text: linear
                .at_most(below(DARKEST_LIGHT_SURFACE, READABLE))
                .into(),
            text_dark: linear
                .at_least(above(LIGHTEST_DARK_SURFACE, READABLE))
                .into(),
            dark_text,
        }
    }
}

/// The luminance with `contrast` to `luminance`, on its dark side.
fn below(luminance: f64, contrast: f64) -> f64 {
    (luminance + 0.05) / contrast - 0.05
}

/// The luminance with `contrast` to `luminance`, on its light side.
fn above(luminance: f64, contrast: f64) -> f64 {
    (luminance + 0.05) * contrast - 0.05
}

/// A colour as amounts of light, where luminance is a plain sum.
#[derive(Clone, Copy)]
struct Linear([f64; 3]);

impl Linear {
    fn luminance(self) -> f64 {
        let [red, green, blue] = self.0;
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    /// Mixed with black until it is no brighter than `luminance`.
    fn at_most(self, luminance: f64) -> Self {
        let now = self.luminance();
        if now <= luminance {
            return self;
        }
        Self(self.0.map(|part| part * luminance / now))
    }

    /// Mixed with white until it is no darker than `luminance`.
    fn at_least(self, luminance: f64) -> Self {
        let now = self.luminance();
        if now >= luminance {
            return self;
        }
        let white = (luminance - now) / (1.0 - now);
        Self(self.0.map(|part| part + white * (1.0 - part)))
    }
}

impl From<Rgb> for Linear {
    fn from(colour: Rgb) -> Self {
        Self([colour.red, colour.green, colour.blue].map(|part| {
            let part = f64::from(part) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        }))
    }
}

impl From<Linear> for Rgb {
    fn from(linear: Linear) -> Self {
        let [red, green, blue] = linear.0.map(|part| {
            let part = if part <= 0.003_130_8 {
                part * 12.92
            } else {
                1.055 * part.powf(1.0 / 2.4) - 0.055
            };
            // In 0..=255: `part` is in 0..=1.
            (part * 255.0).round() as u8
        });
        Self { red, green, blue }
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::model::Settings;

    use super::*;

    const BLUE: Rgb = Settings::DEFAULT_OWN_ACCENT;

    #[test]
    fn a_readable_colour_fills_as_it_is() {
        let shades = Shades::of(BLUE);
        assert!(!shades.dark_text);
        assert_eq!(shades.fill, BLUE);
        assert_eq!(shades.text, BLUE);
        // Too dark to be written on black.
        assert!(Linear::from(shades.text_dark).luminance() > Linear::from(BLUE).luminance());
    }

    #[test]
    fn a_pale_colour_gets_dark_text() {
        let yellow = Rgb::new(0xF2, 0xB2, 0x33);
        let shades = Shades::of(yellow);
        assert!(shades.dark_text);
        assert_eq!(shades.fill, yellow);
        assert_eq!(shades.fill_dark, yellow);
        assert_ne!(shades.text, yellow, "unreadable on white");
    }

    #[test]
    fn black_and_white_become_greys_where_they_would_vanish() {
        let white = Shades::of(Rgb::new(255, 255, 255));
        assert_eq!(white.fill_dark, Rgb::new(255, 255, 255));
        let black = Shades::of(Rgb::new(0, 0, 0));
        assert_eq!(black.fill, Rgb::new(0, 0, 0));
        for grey in [white.fill, white.text, black.fill_dark, black.text_dark] {
            assert!(grey.red == grey.green && grey.green == grey.blue, "{grey}");
            assert!((60..225).contains(&grey.red), "{grey}");
        }
    }

    #[test]
    fn only_the_own_accent_brings_a_style() {
        assert_eq!(accent_look(Accent::Teal, BLUE), ("teal", None));
        let (name, style) = accent_look(Accent::Own, BLUE);
        assert_eq!(name, "own");
        let style = style.unwrap();
        assert!(style.starts_with(&format!("--pick: {BLUE};")), "{style}");
        assert_eq!(
            accent_look(Accent::Own, Rgb::new(255, 255, 0)).0,
            "own-pale"
        );
    }
}
