//! The stylesheet and the theme attribute.

use pulse_core::model::Theme;

/// The design tokens and the component styles, in that order; the client
/// puts them in the window's head, the preview in each page.
pub const STYLESHEET: &str = concat!(
    include_str!("../assets/tokens.css"),
    "\n",
    include_str!("../assets/components.css"),
);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylesheet_contains_tokens_then_components() {
        let tokens = STYLESHEET.find("--accent:").unwrap_or(usize::MAX);
        let focus = STYLESHEET.find(":focus-visible").unwrap_or(0);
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
                theme == Theme::Light || STYLESHEET.contains(&selector),
                "{selector}"
            );
        }
    }
}
