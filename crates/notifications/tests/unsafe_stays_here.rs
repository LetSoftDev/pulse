//! `unsafe` lives in three files (docs/ENGINEERING.md §5, ADR 0015, 0037 and
//! 0041).
//!
//! The workspace forbids `unsafe_code`, but the compiler does not apply
//! that lint to `unsafe` written inside another crate's macro
//! (`objc2::define_class!`, `objc2::extern_methods!`). This test covers that gap.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

const ALLOWED: [&str; 3] = [
    "crates/contacts/src/macos/framework.rs",
    "crates/device-owner/src/macos/framework.rs",
    "crates/notifications/src/macos/delegate.rs",
];

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// Whether `text` has the keyword `unsafe` outside `//` comments. Meant
/// to err on the strict side: the word in a block comment or inside a
/// string counts too, except where it cannot be code: right after a `"`,
/// or followed by `-` (the `'unsafe-inline'` of a content policy).
fn uses_unsafe(text: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.lines().map(without_comment).any(|code| {
        code.match_indices("unsafe").any(|(at, found)| {
            let before = code[..at].chars().next_back();
            let after = code[at + found.len()..].chars().next();
            !before.is_some_and(|c| word(c) || c == '"')
                && !after.is_some_and(|c| word(c) || c == '-')
        })
    })
}

/// `line` up to a `//` that starts it or follows a space (so not the one
/// in `https://`).
fn without_comment(line: &str) -> &str {
    if line.trim_start().starts_with("//") {
        return "";
    }
    line.split(" //").next().unwrap_or(line)
}

#[test]
fn only_the_three_macos_files_use_unsafe() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["apps", "crates", "xtask"] {
        rust_files(&root.join(dir), &mut files);
    }
    let this = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/unsafe_stays_here.rs");
    let this = this.canonicalize().unwrap();
    let mut with_unsafe: Vec<String> = files
        .iter()
        .filter(|path| path.canonicalize().unwrap() != this)
        .filter(|path| uses_unsafe(&std::fs::read_to_string(path).unwrap()))
        .map(|path| path.strip_prefix(&root).unwrap().display().to_string())
        .collect();
    with_unsafe.sort();
    assert_eq!(with_unsafe, ALLOWED);
}

#[test]
fn the_checker_finds_the_keyword_only() {
    for code in [
        "unsafe { f() }",
        "#[unsafe(method(new))]",
        "unsafe impl<T> Send for X<T> {}",
        "unsafe impl",
        "unsafe",
        "unsafe /* why */ {",
        r#"let x = "https://a.example"; unsafe { f() }"#,
    ] {
        assert!(uses_unsafe(code), "{code}");
    }
    for code in [
        "// unsafe in a comment",
        "    /// unsafe in docs",
        "f(); // unsafe",
        "let unsafe_code = 1;",
        "\"style-src 'unsafe-inline'\"",
        r#"#[error("unsafe directory")]"#,
    ] {
        assert!(!uses_unsafe(code), "{code}");
    }
}
