//! The stylesheet and the window's smallest size.

use std::sync::LazyLock;

use base64::Engine as _;

/// Inter 4.1, the roman variable font (all weights; no italic is used).
/// OFL 1.1, see `assets/fonts/OFL.txt`.
const INTER: &[u8] = include_bytes!("../assets/fonts/InterVariable.woff2");

/// The design tokens, the component styles and those of single screens,
/// in that order.
const TOKENS_AND_COMPONENTS: &str = concat!(
    include_str!("../assets/tokens.css"),
    "\n",
    include_str!("../assets/components.css"),
    "\n",
    include_str!("../assets/welcome.css"),
    "\n",
    include_str!("../assets/settings.css"),
    "\n",
    include_str!("../assets/appearance.css"),
    "\n",
    include_str!("../assets/people.css"),
    "\n",
    include_str!("../assets/reactions.css"),
    "\n",
    include_str!("../assets/templates.css"),
);

/// Built once: the WebView has no asset server, so the font travels
/// inside the stylesheet as a `data:` URL.
static STYLESHEET: LazyLock<String> = LazyLock::new(|| {
    let font = base64::engine::general_purpose::STANDARD.encode(INTER);
    format!(
        "@font-face {{ font-family: \"Inter\"; font-style: normal; \
         font-weight: 100 900; font-display: block; \
         src: url(\"data:font/woff2;base64,{font}\") format(\"woff2\"); }}\n\
         {TOKENS_AND_COMPONENTS}"
    )
});

/// The whole stylesheet: the Inter font face, the design tokens and the
/// component and screen styles, in that order; the client puts it in the window's
/// head, the preview in each page.
#[must_use]
pub fn stylesheet() -> &'static str {
    &STYLESHEET
}

/// The narrowest window, in points. The chat list and the pane both fit
/// into it, so no style needs to hide one of them.
pub const MIN_WINDOW_WIDTH: u32 = 860;

#[cfg(test)]
mod tests {
    use pulse_core::model::Theme;

    use super::*;
    use crate::view::settings::{ACCENTS, DARK_THEMES, LIGHT_THEMES};

    #[test]
    fn styles_for_narrow_windows_are_for_windows_that_exist() {
        let widths: Vec<u32> = stylesheet()
            .split("@media (max-width: ")
            .skip(1)
            .map(|rule| {
                let (width, _) = rule.split_once("px").expect("a width in px");
                width.parse().expect("a whole number")
            })
            .collect();
        assert!(!widths.is_empty(), "no styles for narrow windows");
        // At the limit itself a rule would work for one width only.
        for width in widths {
            assert!(width > MIN_WINDOW_WIDTH, "{width} px");
        }
    }

    #[test]
    fn the_stylesheet_embeds_inter() {
        let css = stylesheet();
        assert!(css.contains("@font-face"), "no @font-face");
        assert!(css.contains("font-family: \"Inter\""), "no Inter family");
        let prefix = "url(\"data:font/woff2;base64,";
        let start = css.find(prefix).expect("a woff2 data URL") + prefix.len();
        let end = start + css[start..].find('"').expect("the URL ends");
        let font = base64::engine::general_purpose::STANDARD
            .decode(&css[start..end])
            .expect("valid base64");
        assert_eq!(font, INTER);
        assert!(font.starts_with(b"wOF2"));
    }

    #[test]
    fn the_font_face_comes_before_the_tokens() {
        let css = stylesheet();
        let face = css.find("@font-face").unwrap_or(usize::MAX);
        let tokens = css.find("--accent:").unwrap_or(0);
        assert!(face < tokens, "font face first");
    }

    #[test]
    fn stylesheet_contains_tokens_then_components() {
        let tokens = stylesheet().find("--accent:").unwrap_or(usize::MAX);
        let focus = stylesheet().find(":focus-visible").unwrap_or(0);
        assert!(tokens < focus, "tokens first");
    }

    /// A browser drops a declaration with a token nobody defines, silently.
    #[test]
    fn every_token_used_is_defined() {
        // A token only the dark has would be missing in the light.
        let css: String = stylesheet()
            .split("/* dark:begin */")
            .map(|part| {
                part.split_once("/* dark:end */")
                    .map_or(part, |(_, rest)| rest)
            })
            .collect();
        // The menu's place comes from `components/menu.rs`.
        // And the picked colour from `own_accent.rs` and `colour_sliders.rs` in
        // `screens/settings`, and the places of emoji from
        // `components/{reactions,emoji_picker}.rs`.
        let given = [
            "--menu-x",
            "--menu-y",
            "--menu-items",
            "--picked",
            "--brightest",
            "--bar-top",
            "--at-x",
            "--at-y",
        ];
        for rest in css.split("var(").skip(1) {
            let (name, _) = rest.split_once([')', ',']).expect("var(…) ends");
            // `…` stands for a name in the comments.
            let defined = css.contains(&format!("  {name}: ")) || given.contains(&name);
            assert!(defined || name.contains('…'), "{name}");
        }
    }

    /// `AppRoot` puts these values on the root element. One without a rule
    /// would show the colours of another.
    #[test]
    fn every_choice_of_colours_has_a_rule() {
        let values = [Theme::System, Theme::Dark].map(|theme| ("theme", theme.as_str()));
        let light = LIGHT_THEMES.map(|theme| ("light", theme.as_str()));
        let dark = DARK_THEMES.map(|theme| ("dark", theme.as_str()));
        let accents = ACCENTS.map(|accent| ("accent", accent.as_str()));
        let own = [("accent", "own"), ("accent", "own-pale")];
        let messages = [("messages", "white-text"), ("messages", "dark-text")];
        for (name, value) in [&values[..], &light, &dark, &accents, &own, &messages].concat() {
            let selector = format!("[data-{name}=\"{value}\"] {{");
            assert!(stylesheet().contains(&selector), "{selector}");
        }
    }
}
