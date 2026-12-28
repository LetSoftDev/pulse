//! Text stays readable (4.5:1, docs/ENGINEERING.md §8) in every theme with
//! every accent, the user's own included: `assets/tokens.css` is read,
//! resolved the way a browser does it, and measured.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use pulse_core::model::{Accent, OwnMessages, Rgb, Settings};
use pulse_ui::view::settings::{ACCENTS, DARK_THEMES, LIGHT_THEMES};
use pulse_ui::view::shades::AccentLook;

const READABLE: f64 = 4.5;

/// Every text colour and every surface.
const TEXTS: [&str; 4] = ["ink", "muted", "accent-text", "danger"];
const SURFACES: [&str; 3] = ["bg", "surface", "surface-2"];

/// What is filled with the accent must stand out from what is around it: the
/// track of a switch, an avatar without the accent, a card.
const DISTINCT: [(&str, f64); 2] = [("line", 1.4), ("surface", 2.2)];

/// The same for a pale accent on a light card (Amber): its dark text tells
/// too, and the place of the knob whether a switch is on.
const DISTINCT_PALE: (&str, f64) = ("surface", 1.35);

/// Neighbours that must not melt into each other: a card on the window, a
/// field or a chosen row on a card, a line on a card. Hardly more than the
/// design has: these are edges, not text.
const APART: [(&str, &str, f64); 3] = [
    ("surface", "bg", 1.08),
    ("surface-2", "surface", 1.09),
    ("line", "surface", 1.25),
];

type Tokens = HashMap<String, String>;

/// Adds the declarations of every rule for one of `selectors`, in the order of
/// the file: they are all equally specific, so the last one wins.
fn apply(css: &str, selectors: &[&str], tokens: &mut Tokens) {
    let mut missing = selectors.to_vec();
    for rule in css.split('}') {
        let Some((rule_selectors, body)) = rule.rsplit_once('{') else {
            continue;
        };
        let rule_selectors: Vec<_> = rule_selectors.split(',').map(str::trim).collect();
        if !selectors.iter().any(|one| rule_selectors.contains(one)) {
            continue;
        }
        missing.retain(|one| !rule_selectors.contains(one));
        for declaration in body.split(';') {
            if let Some((name, value)) = declaration.trim().split_once(':')
                && let Some(name) = name.trim().strip_prefix("--")
            {
                tokens.insert(name.to_owned(), value.trim().to_owned());
            }
        }
    }
    assert!(missing.is_empty(), "no rule for {missing:?}");
}

/// The tokens of the root element with these attributes.
fn tokens(dark: bool, theme: &str, accent: &str, messages: Option<&str>) -> Tokens {
    let mode = if dark { "dark" } else { "light" };
    let mut selectors = vec![
        "[data-theme]".to_owned(),
        "[data-accent]".to_owned(),
        format!("[data-accent=\"{accent}\"]"),
        format!("[data-{mode}]"),
        format!("[data-{mode}=\"{theme}\"]"),
    ];
    if dark {
        selectors.push("[data-theme=\"dark\"]".to_owned());
    }
    if let Some(messages) = messages {
        selectors.push(format!("[data-messages=\"{messages}\"]"));
    }
    let selectors: Vec<_> = selectors.iter().map(String::as_str).collect();
    let mut tokens = Tokens::new();
    apply(&css(), &selectors, &mut tokens);
    tokens
}

/// The tokens without the comments.
fn css() -> String {
    include_str!("../assets/tokens.css")
        .split("/*")
        .enumerate()
        .map(|(index, part)| match index {
            0 => part,
            _ => part.split_once("*/").unwrap().1,
        })
        .collect()
}

/// What a token ends in, through every `var(--…)`.
fn resolved<'a>(tokens: &'a Tokens, name: &str) -> &'a str {
    let mut value = tokens
        .get(name)
        .unwrap_or_else(|| panic!("no token {name}"));
    while let Some(next) = value.strip_prefix("var(--") {
        let next = next.trim_end_matches(')');
        value = tokens
            .get(next)
            .unwrap_or_else(|| panic!("no token {next}"));
    }
    value
}

/// The `#RRGGBB` of a token.
fn color(tokens: &Tokens, name: &str) -> [f64; 3] {
    let hex = resolved(tokens, name).strip_prefix('#').unwrap();
    [0, 2, 4].map(|at| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0)
}

/// The `rgba(…)` of a token over `back`.
fn over(tokens: &Tokens, name: &str, back: [f64; 3]) -> [f64; 3] {
    let value = resolved(tokens, name);
    let parts = value.strip_prefix("rgba(").unwrap().trim_end_matches(')');
    let parts: Vec<f64> = parts
        .split(',')
        .map(|part| part.trim().parse().unwrap())
        .collect();
    let alpha = parts[3];
    [0, 1, 2].map(|part| parts[part] / 255.0 * alpha + back[part] * (1.0 - alpha))
}

/// WCAG 2 relative luminance and contrast.
fn contrast(one: [f64; 3], other: [f64; 3]) -> f64 {
    let luminance = |rgb: [f64; 3]| {
        let [r, g, b] = rgb.map(|part| {
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// Every theme, and whether it is dark.
fn themes() -> impl Iterator<Item = (bool, &'static str)> {
    let light = LIGHT_THEMES.map(|theme| (false, theme.as_str()));
    let dark = DARK_THEMES.map(|theme| (true, theme.as_str()));
    light.into_iter().chain(dark)
}

/// Every look: its name and its tokens.
fn looks() -> impl Iterator<Item = (String, Tokens)> {
    let own = cube(17).map(|colour| (colour, OwnMessages::Accent));
    ready_looks().into_iter().chain(own_looks(own))
}

/// The looks with the accents that are ready.
fn ready_looks() -> Vec<(String, Tokens)> {
    let mut looks = Vec::new();
    for (dark, theme) in themes() {
        for accent in ACCENTS.map(|accent| accent.as_str()) {
            looks.push((
                format!("{theme}, {accent}"),
                tokens(dark, theme, accent, None),
            ));
        }
    }
    looks
}

/// The looks with colours a user may pick. One at a time: there are thousands.
fn own_looks(
    colours: impl Iterator<Item = (Rgb, OwnMessages)> + Clone,
) -> impl Iterator<Item = (String, Tokens)> {
    themes().flat_map(move |(dark, theme)| {
        // The rules are read once for a theme, not for every colour.
        let mut rules = HashMap::new();
        colours.clone().map(move |(own_accent, own_messages)| {
            let look = AccentLook::of(&Settings {
                accent: Accent::Own,
                own_accent,
                own_messages,
                ..Settings::default()
            });
            let rules = rules
                .entry((look.accent, look.messages))
                .or_insert_with(|| tokens(dark, theme, look.accent, look.messages));
            let mut tokens = rules.clone();
            for declaration in look.style.unwrap().split("; ") {
                let (name, value) = declaration.split_once(": ").unwrap();
                let name = name.strip_prefix("--").unwrap().to_owned();
                tokens.insert(name, value.to_owned());
            }
            (format!("{theme}, {own_accent}, {own_messages}"), tokens)
        })
    })
}

/// Colours from everywhere in the cube.
fn cube(step: usize) -> impl Iterator<Item = Rgb> + Clone {
    let steps = move || (0..=u8::MAX).step_by(step);
    steps().flat_map(move |red| {
        steps().flat_map(move |green| steps().map(move |blue| Rgb::new(red, green, blue)))
    })
}

/// The places of the gradient of the user's own messages.
fn message_places(tokens: &Tokens) -> impl Iterator<Item = [f64; 3]> {
    let (from, to) = (color(tokens, "message-from"), color(tokens, "message-to"));
    (0..=20).map(move |at| {
        let at = f64::from(at) / 20.0;
        [0, 1, 2].map(|part| from[part] + (to[part] - from[part]) * at)
    })
}

#[test]
fn text_is_readable_in_every_theme_with_every_accent() {
    let mut faint = Vec::new();
    for (look, tokens) in looks() {
        let pairs = TEXTS
            .iter()
            .flat_map(|text| SURFACES.map(|surface| (*text, surface)))
            .chain([
                ("on-accent", "accent"),
                ("on-danger", "danger"),
                ("on-message", "message-from"),
            ]);
        for (text, back) in pairs {
            let found = contrast(color(&tokens, text), color(&tokens, back));
            if found < READABLE {
                faint.push(format!("{look}: {text} on {back} {found:.2}"));
            }
        }
    }
    assert!(faint.is_empty(), "{}", faint.join("\n"));
}

/// What is wrong with the text of a quote or a file in the user's message.
fn faint_quote(look: &str, tokens: &Tokens) -> Option<String> {
    let text = color(tokens, "on-message");
    let least = message_places(tokens)
        .map(|place| contrast(text, over(tokens, "quote-on-message", place)))
        .fold(f64::MAX, f64::min);
    (least < READABLE).then(|| format!("{look}: in a quote {least:.2}"))
}

#[test]
fn quotes_are_readable_in_messages_with_the_accent() {
    let faint: Vec<_> = looks()
        .filter_map(|(look, tokens)| faint_quote(&look, &tokens))
        .collect();
    assert!(faint.is_empty(), "{}", faint.join("\n"));
}

#[test]
fn the_knob_is_seen_on_every_switch_that_is_on() {
    let mut lost = Vec::new();
    for (look, tokens) in looks() {
        let found = contrast(color(&tokens, "knob-on-accent"), color(&tokens, "accent"));
        if found < DISTINCT_PALE.1 {
            lost.push(format!("{look}: {found:.2}"));
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn text_is_readable_everywhere_on_a_gradient() {
    let pairs = cube(85).flat_map(|from| cube(85).map(move |to| OwnMessages::Gradient(from, to)));
    let blue = Settings::DEFAULT_OWN_ACCENT;
    let mut faint = Vec::new();
    for (look, tokens) in own_looks(pairs.map(|messages| (blue, messages))) {
        let text = color(&tokens, "on-message");
        let least = message_places(&tokens)
            .map(|place| contrast(text, place))
            .fold(f64::MAX, f64::min);
        if least < READABLE {
            faint.push(format!("{look}: {least:.2}"));
        }
        faint.extend(faint_quote(&look, &tokens));
        let surface = color(&tokens, "surface");
        for end in ["message-from", "message-to"] {
            let found = contrast(color(&tokens, end), surface);
            if found < DISTINCT_PALE.1 {
                faint.push(format!("{look}: {end} on surface {found:.2}"));
            }
        }
    }
    assert!(faint.is_empty(), "{} {}", faint.len(), faint.join("\n"));
}

#[test]
fn what_the_accent_fills_stands_out() {
    let mut lost = Vec::new();
    for (look, tokens) in looks() {
        let pale = color(&tokens, "surface") > color(&tokens, "ink")
            && color(&tokens, "on-accent") == color(&tokens, "ink");
        let floors = if pale {
            &[DISTINCT_PALE][..]
        } else {
            &DISTINCT
        };
        for &(around, floor) in floors {
            let found = contrast(color(&tokens, "accent"), color(&tokens, around));
            if found < floor {
                lost.push(format!("{look}: accent on {around} {found:.2}"));
            }
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn surfaces_do_not_melt_into_each_other() {
    let mut melted = Vec::new();
    for (look, tokens) in ready_looks() {
        for (one, other, floor) in APART {
            let found = contrast(color(&tokens, one), color(&tokens, other));
            if found < floor {
                melted.push(format!("{look}: {one} on {other} {found:.2}"));
            }
        }
    }
    assert!(melted.is_empty(), "{}", melted.join("\n"));
}

#[test]
fn every_theme_has_its_own_window() {
    let light = LIGHT_THEMES.map(|theme| color(&tokens(false, theme.as_str(), "blue", None), "bg"));
    let dark = DARK_THEMES.map(|theme| color(&tokens(true, theme.as_str(), "blue", None), "bg"));
    for [one, two, three] in [light, dark] {
        assert!(one != two && two != three && one != three);
    }
}

/// The page shows at the edges when the window is scrolled past its end.
/// The first theme of each kind is on `:root` already.
#[test]
fn a_theme_colours_the_page_behind_the_app() {
    let light = LIGHT_THEMES.map(|theme| ("light", theme.as_str()));
    let dark = DARK_THEMES.map(|theme| ("dark", theme.as_str()));
    for (mode, theme) in light.into_iter().skip(1).chain(dark.into_iter().skip(1)) {
        let page = format!(":root:has(.app[data-{mode}=\"{theme}\"])");
        apply(&css(), &[&page], &mut Tokens::new());
    }
}

/// The picker of an accent has a light and a dark sample in either app.
#[test]
fn a_sample_does_not_colour_the_page() {
    let css = css();
    let pages: Vec<_> = css.split(":root:has(").skip(1).collect();
    assert!(!pages.is_empty());
    for page in pages {
        assert!(page.starts_with(".app["), "{}", &page[..40]);
    }
}

#[test]
fn the_logo_takes_the_accent() {
    for (look, tokens) in looks() {
        assert_eq!(color(&tokens, "logo-b"), color(&tokens, "accent"), "{look}");
    }
}

#[test]
fn mono_and_ink_ignore_the_accent() {
    for (dark, theme) in [(false, "mono"), (true, "ink")] {
        let blue = tokens(dark, theme, "blue", None);
        let plum = tokens(dark, theme, "plum", None);
        for name in [
            "accent",
            "on-accent",
            "accent-text",
            "message-from",
            "message-to",
        ] {
            assert_eq!(color(&blue, name), color(&plum, name), "{theme}: {name}");
        }
        assert_eq!(color(&blue, "accent"), color(&blue, "ink"), "{theme}");
    }
}

#[test]
fn contrast_is_measured_as_wcag_says() {
    let (black, white, grey) = ([0.0; 3], [1.0; 3], [f64::from(0x76_u8) / 255.0; 3]);
    assert!((contrast(black, white) - 21.0).abs() < 0.01);
    assert!((contrast(grey, white) - 4.54).abs() < 0.01);
}
