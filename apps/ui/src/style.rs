//! The stylesheet and the theme attribute.

use std::sync::LazyLock;

use base64::Engine as _;
use pulse_core::model::Theme;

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
    include_str!("../assets/people.css"),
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

/// The value of the root element's `data-theme` attribute for `theme`
/// (`tokens.css` defines the three).
#[must_use]
pub const fn theme_attr(theme: Theme) -> &'static str {
    match theme {
        Theme::System => "system",
        Theme::Light => "light",
        Theme::Dark => "dark",
    }
}

/// The narrowest window, in points. The chat list and the pane both fit
/// into it, so no style needs to hide one of them.
pub const MIN_WINDOW_WIDTH: u32 = 860;

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn theme_attribute_values() {
        assert_eq!(theme_attr(Theme::System), "system");
        assert_eq!(theme_attr(Theme::Light), "light");
        assert_eq!(theme_attr(Theme::Dark), "dark");
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            let selector = format!("[data-theme=\"{}\"]", theme_attr(theme));
            assert!(
                theme == Theme::Light || stylesheet().contains(&selector),
                "{selector}"
            );
        }
    }
}
