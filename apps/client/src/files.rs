//! Writing a file into a folder without overwriting anything (plan
//! decision 10): `a.pdf`, then `a (1).pdf`, `a (2).pdf`…, tagged as
//! downloaded (plan U48).

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::Path;

/// The longest file name macOS allows, in bytes.
const MAX_NAME_BYTES: usize = 255;
/// The most numbered names tried before giving up.
const MAX_NUMBER: u32 = 999;
/// An extension longer than this is treated as part of the name.
const MAX_EXTENSION_BYTES: usize = 32;

/// Writes `bytes` to a new file in `dir` named `name`, or a numbered
/// variant if that name is taken, and returns the name used. An existing
/// file is never overwritten; a name that could leave `dir` becomes
/// `file`.
pub fn save_into(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<String> {
    let (stem, extension) = split(safe_name(name));
    let numbered = format!(" ({MAX_NUMBER})");
    let stem = truncate(stem, MAX_NAME_BYTES - extension.len() - numbered.len());
    for number in 0..=MAX_NUMBER {
        let candidate = if number == 0 {
            format!("{stem}{extension}")
        } else {
            format!("{stem} ({number}){extension}")
        };
        let path = dir.join(&candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(candidate);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "every numbered name is taken",
    ))
}

/// [`save_into`], then the saved file is tagged with `tag` (the
/// quarantine flag), so Gatekeeper treats it as downloaded. The file is
/// kept when tagging fails: the user asked for it, and a browser's
/// download without the flag is no worse. Only the error kind is logged,
/// never the name or the path (ENGINEERING §2).
pub fn save_and_tag(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    tag: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<String> {
    let saved = save_into(dir, name, bytes)?;
    if let Err(error) = tag(&dir.join(&saved)) {
        tracing::warn!(kind = ?error.kind(), "a saved file could not be marked as downloaded");
    }
    Ok(saved)
}

/// The name itself, or `file` when it is empty, hidden, or holds a path
/// separator or a control character. The core already sanitizes
/// attachment names; this is the last check before the file system.
pub fn safe_name(name: &str) -> &str {
    let name = name.trim();
    let unsafe_name = name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control);
    if unsafe_name { "file" } else { name }
}

/// `report.pdf` → (`report`, `.pdf`); no extension when there is no dot
/// after the first character or it is too long to be one.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= MAX_EXTENSION_BYTES => name.split_at(dot),
        _ => (name, ""),
    }
}

/// At most `max` bytes of `text`, cut on a character boundary.
fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_clash_gets_a_number_before_the_extension() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(save_into(dir.path(), "a.pdf", b"1").unwrap(), "a.pdf");
        assert_eq!(save_into(dir.path(), "a.pdf", b"2").unwrap(), "a (1).pdf");
        assert_eq!(save_into(dir.path(), "a.pdf", b"3").unwrap(), "a (2).pdf");
        assert_eq!(std::fs::read(dir.path().join("a (1).pdf")).unwrap(), b"2");
    }

    #[test]
    fn a_name_without_extension() {
        let dir = tempfile::tempdir().unwrap();
        save_into(dir.path(), "notes", b"1").unwrap();
        assert_eq!(save_into(dir.path(), "notes", b"2").unwrap(), "notes (1)");
    }

    #[test]
    fn unsafe_names_become_file() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "",
            "  ",
            ".hidden",
            "../up.pdf",
            "a/b.pdf",
            "a\\b",
            "bell\u{7}",
        ] {
            let saved = save_into(dir.path(), name, b"x").unwrap();
            assert!(saved.starts_with("file"), "{name:?} saved as {saved}");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 7);
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("plan.pdf"), b"mine").unwrap();
        save_into(dir.path(), "plan.pdf", b"theirs").unwrap();
        assert_eq!(std::fs::read(dir.path().join("plan.pdf")).unwrap(), b"mine");
    }

    #[test]
    fn a_saved_file_is_tagged() {
        let dir = tempfile::tempdir().unwrap();
        let mut tagged = Vec::new();
        let saved = save_and_tag(dir.path(), "a.pdf", b"1", |path| {
            tagged.push(path.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(saved, "a.pdf");
        assert_eq!(tagged, [dir.path().join("a.pdf")]);
    }

    #[test]
    fn a_failed_tag_keeps_the_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let saved = save_and_tag(dir.path(), "a.pdf", b"1", |_| {
            Err(io::Error::other("no xattr"))
        })
        .unwrap();
        assert_eq!(std::fs::read(dir.path().join(saved)).unwrap(), b"1");
    }

    #[test]
    fn long_names_are_shortened_before_numbering() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("{}.pdf", "ж".repeat(200));
        let first = save_into(dir.path(), &long, b"1").unwrap();
        let second = save_into(dir.path(), &long, b"2").unwrap();
        for name in [&first, &second] {
            assert!(name.len() <= MAX_NAME_BYTES, "{} bytes", name.len());
            assert!(name.ends_with(".pdf"));
        }
        assert!(second.ends_with(" (1).pdf"));
    }
}
