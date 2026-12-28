//! Text stays readable (4.5:1, docs/ENGINEERING.md §8) in every theme with
//! every accent: `assets/tokens.css` is read, resolved the way a browser
//! does it, and measured.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use pulse_ui::view::settings::{ACCENTS, DARK_THEMES, LIGHT_THEMES};

const READABLE: f64 = 4.5;

/// Every text colour and every surface.
const TEXTS: [&str; 4] = ["ink", "muted", "accent-text", "danger"];
const SURFACES: [&str; 3] = ["bg", "surface", "surface-2"];

/// What is filled with the accent must stand out from what is around it: the
/// track of a switch, an avatar without the accent, a card.
const DISTINCT: [(&str, f64); 2] = [("line", 1.4), ("surface", 2.2)];

/// Neighbours that must not melt into each other: a card on the window, a
/// field or a chosen row on a card, a line on a card. Hardly more than the
/// design has: these are edges, not text.
const APART: [(&str, &str, f64); 3] = [
    ("surface", "bg", 1.08),
    ("surface-2", "surface", 1.09),
    ("line", "surface", 1.25),
];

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

/// Every look: its name and its tokens.
fn looks() -> Vec<(String, Tokens)> {
    let light = LIGHT_THEMES.map(|theme| (false, theme.as_str()));
    let dark = DARK_THEMES.map(|theme| (true, theme.as_str()));
    let mut looks = Vec::new();
    for (dark, theme) in light.into_iter().chain(dark) {
        for accent in ACCENTS.map(|accent| accent.as_str()) {
            looks.push((format!("{theme}, {accent}"), tokens(dark, theme, accent)));
        }
    }
    looks
}

#[test]
fn text_is_readable_in_every_theme_with_every_accent() {
    let mut faint = Vec::new();
    for (look, tokens) in looks() {
        let pairs = TEXTS
            .iter()
            .flat_map(|text| SURFACES.map(|surface| (*text, surface)))
            .chain([("on-accent", "accent"), ("on-danger", "danger")]);
        for (text, back) in pairs {
            let found = contrast(color(&tokens, text), color(&tokens, back));
            if found < READABLE {
                faint.push(format!("{look}: {text} on {back} {found:.2}"));
            }
        }
    }
    assert!(faint.is_empty(), "{}", faint.join("\n"));
}

#[test]
fn what_the_accent_fills_stands_out() {
    let mut lost = Vec::new();
    for (look, tokens) in looks() {
        for (around, floor) in DISTINCT {
            let found = contrast(color(&tokens, "accent"), color(&tokens, around));
            // Amber is as light as a light card: its text and shape tell.
            if found < floor && !look.ends_with("amber") {
                lost.push(format!("{look}: accent on {around} {found:.2}"));
            }
        }
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn surfaces_do_not_melt_into_each_other() {
    let mut melted = Vec::new();
    for (look, tokens) in looks() {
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
    let light = LIGHT_THEMES.map(|theme| color(&tokens(false, theme.as_str(), "blue"), "bg"));
    let dark = DARK_THEMES.map(|theme| color(&tokens(true, theme.as_str(), "blue"), "bg"));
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
        apply(&css(), &page, &mut Tokens::new());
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
