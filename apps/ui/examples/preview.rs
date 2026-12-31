//! Writes every screen of `pulse_ui::preview::gallery` as a static HTML
//! page, light and dark and in both languages, some in other colours too,
//! plus an index page:
//! `cargo xtask preview` (or `cargo run -p pulse-ui --example preview --
//! <dir>`). Open `<dir>/index.html` in a browser; no window, core or
//! network is involved.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use pulse_core::model::{Accent, DarkTheme, LightTheme, OwnMessages, Rgb, Settings, Theme};
use pulse_ui::i18n::Language;
use pulse_ui::preview::{dom, dom_in_colours, gallery::SCREENS};
use pulse_ui::style::stylesheet;

/// The screens shown in other colours.
const COLOURED: [&str; 10] = [
    "chats-menu",
    "conversation-emoji",
    "conversation-files",
    "conversation-forwarded",
    "conversation-reactions",
    "forward",
    "people-card",
    "quick-reactions",
    "settings",
    "welcome",
];

/// Every theme once, with accents that are hard to read on or with, and
/// [`OWN`].
const COLOURS: [(LightTheme, DarkTheme, Accent); 6] = [
    (LightTheme::Mono, DarkTheme::Ink, Accent::Rose),
    (LightTheme::Sky, DarkTheme::Midnight, Accent::Teal),
    (LightTheme::Classic, DarkTheme::Graphite, Accent::Amber),
    (LightTheme::Classic, DarkTheme::Graphite, Accent::Graphite),
    (LightTheme::Classic, DarkTheme::Midnight, Accent::Lime),
    (LightTheme::Sky, DarkTheme::Graphite, Accent::Own),
];

/// A colour somebody may pick.
const OWN: Rgb = Rgb::new(0x24, 0x81, 0xCC);
const OWN_MESSAGES: OwnMessages =
    OwnMessages::Gradient(Rgb::new(0x3D, 0xF8, 0xF1), Rgb::new(0xC0, 0x60, 0xF0));

fn main() -> std::io::Result<()> {
    let out = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/preview"), PathBuf::from);
    std::fs::create_dir_all(&out)?;
    let mut index = String::from(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Pulse screens</title><style>body{font:16px/1.5 system-ui;margin:32px}\
         td,th{padding:4px 12px;text-align:left}</style></head><body>\
         <h1>Pulse screens</h1><p>Rendered by <code>cargo xtask preview</code> from \
         <code>pulse_ui::preview::gallery</code>. The design references are in \
         <code>docs/design/reference/</code> of a checkout that has them.</p>\
         <table><tr><th>Screen</th><th>English</th><th>Russian</th></tr>",
    );
    for (name, body) in SCREENS {
        let _ = write!(index, "<tr><td>{name}</td>");
        for language in [Language::English, Language::Russian] {
            index.push_str("<td>");
            for theme in [Theme::Light, Theme::Dark] {
                let file = format!("{name}-{}-{}.html", language.tag(), theme.as_str());
                let html = dioxus_ssr::render(&dom(language, theme, *body));
                std::fs::write(out.join(&file), page(name, language, &html))?;
                let _ = write!(index, "<a href=\"{file}\">{}</a> ", theme.as_str());
            }
            index.push_str("</td>");
        }
        index.push_str("</tr>");
    }
    index.push_str("</table><h2>Other colours</h2>");
    write_coloured(&out, &mut index)?;
    index.push_str("</body></html>");
    std::fs::write(out.join("index.html"), index)?;
    println!("{}", out.join("index.html").display());
    Ok(())
}

/// Writes [`COLOURED`] in each of [`COLOURS`], in English.
fn write_coloured(out: &Path, index: &mut String) -> std::io::Result<()> {
    for (name, body) in SCREENS.iter().filter(|(name, _)| COLOURED.contains(name)) {
        let _ = write!(index, "<p>{name}: ");
        for (light_theme, dark_theme, accent) in COLOURS {
            for theme in [Theme::Light, Theme::Dark] {
                let settings = Settings {
                    theme,
                    light_theme,
                    dark_theme,
                    accent,
                    own_accent: OWN,
                    own_messages: OWN_MESSAGES,
                    ..Settings::default()
                };
                let colours = match theme {
                    Theme::Dark => dark_theme.as_str(),
                    Theme::Light | Theme::System => light_theme.as_str(),
                };
                let look = format!("{colours}-{}", accent.as_str());
                let file = format!("{name}-{look}.html");
                let html = dioxus_ssr::render(&dom_in_colours(Language::English, settings, *body));
                std::fs::write(out.join(&file), page(name, Language::English, &html))?;
                let _ = write!(index, "<a href=\"{file}\">{look}</a> ");
            }
        }
        index.push_str("</p>");
    }
    Ok(())
}

fn page(name: &str, language: Language, body: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\">\
         <title>Pulse · {name}</title><style>{}</style></head>\
         <body>{body}</body></html>",
        language.tag(),
        stylesheet()
    )
}
