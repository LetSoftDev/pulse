//! Text stays readable (4.5:1, docs/ENGINEERING.md §8) in every theme with
//! every accent: `assets/tokens.css` is read, resolved the way a browser
//! does it, and measured.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use pulse_ui::view::settings::{ACCENTS, DARK_THEMES, LIGHT_THEMES};

const READABLE: f64 = 4.5;

/// Every text colour and every surface; in a conversation they are the
/// theme's.
const TEXTS: [&str; 4] = ["ink", "muted", "accent-text", "danger"];
const SURFACES: [&str; 3] = ["bg", "surface", "surface-2"];

/// What is filled with the accent must stand out from what is around it: the
/// track of a switch, an avatar without the accent, a card.
const DISTINCT: [(&str, f64); 2] = [("line", 1.4), ("surface", 2.2)];

type Tokens = HashMap<String, String>;

/// Adds the declarations of the rule whose selectors include `selector`.
fn apply(css: &str, selector: &str, tokens: &mut Tokens) {
    let mut found = false;
    for rule in css.split('}') {
        let Some((selectors, body)) = rule.rsplit_once('{') else {
            continue;
        };
        if !selectors.split(',').any(|one| one.trim() == selector) {
            continue;
        }
        found = true;
        for declaration in body.split(';') {
            if let Some((name, value)) = declaration.trim().split_once(':')
                && let Some(name) = name.trim().strip_prefix("--")
            {
                tokens.insert(name.to_owned(), value.trim().to_owned());
            }
        }
    }
    assert!(found, "no rule for {selector}");
}

/// The tokens of the root element with these attributes.
fn tokens(dark: bool, theme: &str, accent: &str) -> Tokens {
    let css = css();
    let mut tokens = Tokens::new();
    apply(&css, "[data-theme]", &mut tokens);
    if dark {
        apply(&css, "[data-theme=\"dark\"]", &mut tokens);
    }
    apply(&css, &format!("[data-accent=\"{accent}\"]"), &mut tokens);
    let mode = if dark { "dark" } else { "light" };
    apply(&css, &format!("[data-{mode}=\"{theme}\"]"), &mut tokens);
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

/// The `#RRGGBB` a token ends in, through every `var(--…)`.
fn color(tokens: &Tokens, name: &str) -> [f64; 3] {
    let mut value = tokens
        .get(name)
        .unwrap_or_else(|| panic!("no token {name}"));
    while let Some(next) = value.strip_prefix("var(--") {
        let next = next.trim_end_matches(')');
        value = tokens
            .get(next)
            .unwrap_or_else(|| panic!("no token {next}"));
    }
    let hex = value.strip_prefix('#').unwrap();
    [0, 2, 4].map(|at| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0)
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

/// Every look: its name, the tokens outside a conversation and in it.
fn looks() -> Vec<(String, Tokens, Tokens)> {
    let light = LIGHT_THEMES.map(|theme| (false, theme.as_str()));
    let dark = DARK_THEMES.map(|theme| (true, theme.as_str()));
    let mut looks = Vec::new();
    for (dark, theme) in light.into_iter().chain(dark) {
        for accent in ACCENTS.map(|accent| accent.as_str()) {
            let window = tokens(dark, theme, accent);
            let mut conversation = window.clone();
            apply(&css(), ".canvas", &mut conversation);
            looks.push((format!("{theme}, {accent}"), window, conversation));
        }
    }
    looks
}

#[test]
fn text_is_readable_in_every_theme_with_every_accent() {
    let mut faint = Vec::new();
    for (look, window, conversation) in looks() {
        for (place, tokens) in [("window", window), ("conversation", conversation)] {
            let pairs = TEXTS
                .iter()
                .flat_map(|text| SURFACES.map(|surface| (*text, surface)))
                .chain([("on-accent", "accent"), ("on-danger", "danger")]);
            for (text, back) in pairs {
                let found = contrast(color(&tokens, text), color(&tokens, back));
                if found < READABLE {
                    faint.push(format!("{look}, {place}: {text} on {back} {found:.2}"));
                }
            }
        }
    }
    assert!(faint.is_empty(), "{}", faint.join("\n"));
}

#[test]
fn what_the_accent_fills_stands_out() {
    let mut lost = Vec::new();
    for (look, window, _) in looks() {
        for (around, floor) in DISTINCT {
            let found = contrast(color(&window, "accent"), color(&window, around));
            // Amber is as light as a light card: its text and shape tell.
            if found < floor && !look.ends_with("amber") {
                lost.push(format!("{look}: accent on {around} {found:.2}"));
            }
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn a_conversation_takes_the_colours_of_the_theme() {
    for (look, window, conversation) in looks() {
        for (inside, theme) in [
            ("bg", "canvas"),
            ("surface", "canvas-surface"),
            ("surface-2", "canvas-surface-2"),
            ("muted", "canvas-muted"),
        ] {
            let (found, chosen) = (color(&conversation, inside), color(&window, theme));
            assert_eq!(found, chosen, "{look}: {inside}");
        }
    }
}

#[test]
fn mono_and_ink_ignore_the_accent() {
    for (dark, theme) in [(false, "mono"), (true, "ink")] {
        let blue = tokens(dark, theme, "blue");
        let plum = tokens(dark, theme, "plum");
        for name in ["accent", "on-accent", "accent-text"] {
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
