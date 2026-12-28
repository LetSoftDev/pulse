//! The shades of the user's own colours (ADR 0026). What is filled with them
//! and what is written in them must be readable in every theme, so each use
//! gets the nearest shade that is. `tests/theme_contrast.rs` measures them on
//! the real themes.

use pulse_core::model::{Accent, OwnMessages, Rgb, Settings};

use super::linear::{Linear, above, below};

/// How bright some colours of `assets/tokens.css` are (WCAG relative
/// luminance): dark text, and the surfaces that are hardest to write on.
const DARK_TEXT: f64 = 0.0034;
const DARKEST_LIGHT_SURFACE: f64 = 0.8397;
const LIGHTEST_DARK_SURFACE: f64 = 0.0149;

/// The contrast of text: 4.5 and a little for rounding to 8 bits.
const READABLE: f64 = 4.6;

/// White text on a colour needs this contrast. Up to [`READABLE`] the colour
/// is darkened, too little to notice; below it, the text is dark and the
/// colour stays as it was picked.
const WHITE_TEXT: f64 = 4.0;

/// How much a message stands out from a light and from a dark surface. On a
/// light one its dark text and its shape tell too, so a bright colour may stay
/// bright: only the brightest are darkened, pure yellow or almost white.
const ON_LIGHT: f64 = 1.4;
const ON_DARK: f64 = 2.3;

/// The knob of a switch is white like the one that is off, unless it could
/// not be seen on the accent.
const WHITE_KNOB: f64 = ON_LIGHT;

/// What puts the user's colours on an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccentLook {
    /// Its `data-accent`.
    pub accent: &'static str,
    /// Its `data-messages`, if messages have colours of their own.
    pub messages: Option<&'static str>,
    /// Its `style`: the shades of own colours.
    pub style: Option<String>,
}

impl AccentLook {
    /// The look of the accent chosen in `settings`.
    #[must_use]
    pub fn of(settings: &Settings) -> Self {
        if settings.accent != Accent::Own {
            return Self {
                accent: settings.accent.as_str(),
                messages: None,
                style: None,
            };
        }
        let accent = Fill::of([settings.own_accent; 2]);
        let mut style = accent_style(settings.own_accent, &accent);
        let messages = match settings.own_messages {
            OwnMessages::Accent => None,
            OwnMessages::Plain(colour) => Some([colour; 2]),
            OwnMessages::Gradient(from, to) => Some([from, to]),
        };
        let messages = messages.map(|ends| {
            let fill = Fill::of(ends);
            style.push_str(&messages_style(&fill));
            if fill.dark_text {
                "dark-text"
            } else {
                "white-text"
            }
        });
        Self {
            accent: if accent.dark_text { "own-pale" } else { "own" },
            messages,
            style: Some(style),
        }
    }
}

/// The `--pick-…` tokens of the accent.
fn accent_style(own: Rgb, fill: &Fill) -> String {
    let linear = Linear::from(own);
    let text = Rgb::from(linear.at_most(below(DARKEST_LIGHT_SURFACE, READABLE)));
    let text_dark = Rgb::from(linear.at_least(above(LIGHTEST_DARK_SURFACE, READABLE)));
    let ([light, _], [dark, _]) = (fill.light, fill.dark);
    let mut style = format!(
        "--pick: {light}; --pick-dark: {dark}; --pick-text: {text}; --pick-text-dark: {text_dark}"
    );
    // While the app is light, no fill is that pale.
    if Linear::from(dark).luminance() > below(1.0, WHITE_KNOB) {
        style.push_str("; --pick-knob-dark: var(--knob-dark)");
    }
    style
}

/// The `--pick-message-…` tokens, to follow [`accent_style`].
fn messages_style(fill: &Fill) -> String {
    let ([from, to], [from_dark, to_dark]) = (fill.light, fill.dark);
    format!(
        "; --pick-message-from: {from}; --pick-message-to: {to}\
         ; --pick-message-from-dark: {from_dark}; --pick-message-to-dark: {to_dark}"
    )
}

/// A gradient to write on. A plain colour is one with equal ends.
struct Fill {
    /// Its ends while the app is light, and while it is dark.
    light: [Rgb; 2],
    dark: [Rgb; 2],
    /// Whether the text on it is dark.
    dark_text: bool,
}

impl Fill {
    fn of(ends: [Rgb; 2]) -> Self {
        let ends = ends.map(Linear::from);
        let average = f64::midpoint(ends[0].luminance(), ends[1].luminance());
        let dark_text = average > below(1.0, WHITE_TEXT);
        let (light, dark) = if dark_text {
            (
                for_dark_text(ends, below(1.0, ON_LIGHT)),
                for_dark_text(ends, 1.0),
            )
        } else {
            // No place between the ends is brighter than both.
            let light = ends.map(|end| end.at_most(below(1.0, READABLE)));
            let seen = above(LIGHTEST_DARK_SURFACE, ON_DARK);
            (light, light.map(|end| end.at_least(seen)))
        };
        Self {
            light: light.map(Rgb::from),
            dark: dark.map(Rgb::from),
            dark_text,
        }
    }
}

/// `ends` no brighter than `most`, and so bright that dark text can be read
/// on the whole gradient. Between two bright colours there may be a darker
/// one: red and cyan meet in grey.
fn for_dark_text(ends: [Linear; 2], most: f64) -> [Linear; 2] {
    const STEPS: u32 = 20;
    let readable = above(DARK_TEXT, READABLE);
    let lifted = |step: u32| {
        let least = readable + (most - readable) * f64::from(step) / f64::from(STEPS);
        ends.map(|end| end.at_most(most).at_least(least))
    };
    (0..STEPS)
        .map(lifted)
        .find(|ends| darkest(*ends) >= readable)
        .unwrap_or_else(|| lifted(STEPS))
}

/// The luminance of the darkest place of a gradient. A browser mixes the
/// 8-bit values, not the light.
fn darkest(ends: [Linear; 2]) -> f64 {
    const PLACES: u32 = 16;
    let [from, to] = ends.map(Rgb::from);
    let place = |at: u32| {
        let mix = |from: u8, to: u8| {
            let mixed = u32::from(from) * (PLACES - at) + u32::from(to) * at;
            // An average of two of them is in 0..=255 too.
            (mixed / PLACES) as u8
        };
        let mixed = Rgb::new(
            mix(from.red, to.red),
            mix(from.green, to.green),
            mix(from.blue, to.blue),
        );
        Linear::from(mixed).luminance()
    };
    (0..=PLACES).map(place).fold(1.0, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: Rgb = Settings::DEFAULT_OWN_ACCENT;
    const YELLOW: Rgb = Rgb::new(0xF2, 0xB2, 0x33);
    const WHITE: Rgb = Rgb::new(255, 255, 255);
    const BLACK: Rgb = Rgb::new(0, 0, 0);

    fn plain(colour: Rgb) -> Fill {
        Fill::of([colour; 2])
    }

    fn look(own_accent: Rgb, own_messages: OwnMessages) -> AccentLook {
        AccentLook::of(&Settings {
            accent: Accent::Own,
            own_accent,
            own_messages,
            ..Settings::default()
        })
    }

    #[test]
    fn a_dark_colour_stays_and_gets_white_text() {
        let fill = plain(BLUE);
        assert!(!fill.dark_text);
        assert_eq!(fill.light, [BLUE; 2]);
    }

    /// Red, green, magenta: white text would be hard to read on them.
    #[test]
    fn a_bright_colour_stays_and_gets_dark_text() {
        let bright = [
            YELLOW,
            Rgb::new(0xFF, 0x3B, 0x30),
            Rgb::new(0x4C, 0xAF, 0x50),
            Rgb::new(0xE5, 0x49, 0xFC),
        ];
        for colour in bright {
            let fill = plain(colour);
            assert!(fill.dark_text, "{colour}");
            assert_eq!((fill.light, fill.dark), ([colour; 2], [colour; 2]));
        }
    }

    #[test]
    fn black_and_white_become_greys_where_they_would_vanish() {
        assert_eq!(plain(WHITE).dark, [WHITE; 2]);
        assert_eq!(plain(BLACK).light, [BLACK; 2]);
        for [grey, _] in [plain(WHITE).light, plain(BLACK).dark] {
            assert!(grey.red == grey.green && grey.green == grey.blue, "{grey}");
            assert!((60..225).contains(&grey.red), "{grey}");
        }
    }

    #[test]
    fn a_gradient_is_lifted_when_its_middle_is_too_dark() {
        let (red, green) = (Rgb::new(255, 0, 0), Rgb::new(0, 200, 0));
        let fill = Fill::of([red, green]);
        assert!(fill.dark_text);
        assert_ne!(fill.light, [red, green]);
        assert!(darkest(fill.light.map(Linear::from)) >= above(DARK_TEXT, 4.5));
        let (cyan, purple) = (Rgb::new(0x3D, 0xD8, 0xF1), Rgb::new(0xC0, 0x60, 0xF0));
        assert_eq!(Fill::of([cyan, purple]).dark, [cyan, purple], "fine as is");
    }

    #[test]
    fn only_own_colours_bring_a_style() {
        let ready = AccentLook::of(&Settings {
            own_messages: OwnMessages::Plain(YELLOW),
            ..Settings::default()
        });
        assert_eq!(
            (ready.accent, ready.messages, ready.style),
            ("blue", None, None)
        );
        let own = look(BLUE, OwnMessages::Accent);
        assert_eq!((own.accent, own.messages), ("own", None));
        let style = own.style.unwrap();
        assert!(style.starts_with(&format!("--pick: {BLUE};")), "{style}");
        assert!(!style.contains("message"), "{style}");
    }

    #[test]
    fn messages_have_a_text_colour_of_their_own() {
        let look = look(BLUE, OwnMessages::Gradient(YELLOW, WHITE));
        assert_eq!((look.accent, look.messages), ("own", Some("dark-text")));
        let style = look.style.unwrap();
        let from = format!("; --pick-message-from: {YELLOW}; ");
        assert!(style.contains(&from), "{style}");
    }

    #[test]
    fn the_knob_is_dark_only_on_an_almost_white_accent() {
        for (colour, dark) in [(BLUE, false), (YELLOW, false), (WHITE, true)] {
            let style = look(colour, OwnMessages::Accent).style.unwrap();
            assert_eq!(style.contains("--pick-knob-dark"), dark, "{colour}");
        }
    }
}
