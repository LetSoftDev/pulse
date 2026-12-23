//! Colors live only in `assets/tokens.css` (docs/ENGINEERING.md §8):
//! components and Rust code use `var(--…)` tokens.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn files(dir: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, extension, found);
        } else if path.extension().is_some_and(|e| e == extension) {
            found.push(path);
        }
    }
}

/// A `#` followed by 3 to 8 hex digits and then no word character, or a
/// color function.
fn raw_colors(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    for (index, _) in text.match_indices('#') {
        let digits = bytes[index + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        let after = bytes.get(index + 1 + digits);
        let ends_word = after.is_none_or(|byte| !(byte.is_ascii_alphanumeric() || *byte == b'_'));
        if (3..=8).contains(&digits) && ends_word {
            found.push(text[index..index + 1 + digits].to_owned());
        }
    }
    for function in ["rgb(", "rgba(", "hsl(", "hsla("] {
        if text.contains(function) {
            found.push(function.to_owned());
        }
    }
    found
}

#[test]
fn colors_live_only_in_tokens_css() {
    let mut checked = Vec::new();
    files(&root().join("assets"), "css", &mut checked);
    checked.retain(|path| !path.ends_with("tokens.css"));
    assert!(checked.len() > 1, "the stylesheets: {checked:?}");
    files(&root().join("src"), "rs", &mut checked);
    files(&root().join("examples"), "rs", &mut checked);
    for path in checked {
        let text = std::fs::read_to_string(&path).unwrap();
        let colors = raw_colors(&text);
        assert!(colors.is_empty(), "{}: {colors:?}", path.display());
    }
}

#[test]
fn the_checker_finds_raw_colors() {
    assert_eq!(raw_colors("color: #0B0B0C;"), ["#0B0B0C"]);
    assert_eq!(raw_colors("a: #fff}"), ["#fff"]);
    assert!(raw_colors("#[component] #[derive(Debug)] #ab_cd").is_empty());
    assert_eq!(raw_colors("x: rgba(0, 0, 0, 1)"), ["rgba("]);
}

#[test]
fn the_dark_blocks_are_identical() {
    let tokens = std::fs::read_to_string(root().join("assets/tokens.css")).unwrap();
    let blocks: Vec<Vec<&str>> = tokens
        .split("/* dark:begin */")
        .skip(1)
        .map(|rest| {
            rest.split("/* dark:end */")
                .next()
                .unwrap()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect()
        })
        .collect();
    assert_eq!(blocks.len(), 2, "one for dark, one for system in dark mode");
    assert_eq!(blocks[0], blocks[1]);
    assert!(blocks[0].iter().any(|line| line.starts_with("--bg:")));
}
