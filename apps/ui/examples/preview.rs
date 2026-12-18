//! Writes every screen of `pulse_ui::preview::gallery` as a static HTML
//! page, in both themes and both languages, plus an index page:
//! `cargo xtask preview` (or `cargo run -p pulse-ui --example preview --
//! <dir>`). Open `<dir>/index.html` in a browser; no window, core or
//! network is involved.

use std::fmt::Write as _;
use std::path::PathBuf;

use pulse_core::model::Theme;
use pulse_ui::i18n::Language;
use pulse_ui::preview::{dom, gallery::SCREENS};
use pulse_ui::style::{stylesheet, theme_attr};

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
                let file = format!("{name}-{}-{}.html", language.tag(), theme_attr(theme));
                let html = dioxus_ssr::render(&dom(language, theme, *body));
                std::fs::write(out.join(&file), page(name, language, &html))?;
                let _ = write!(index, "<a href=\"{file}\">{}</a> ", theme_attr(theme));
            }
            index.push_str("</td>");
        }
        index.push_str("</tr>");
    }
    index.push_str("</table></body></html>");
    std::fs::write(out.join("index.html"), index)?;
    println!("{}", out.join("index.html").display());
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
