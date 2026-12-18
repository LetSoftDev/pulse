//! The workspace's library crates (`crates/*`, and the libraries under
//! `apps/`), for the per-crate check in `ci`.
//!
//! `cargo test --workspace --all-features` builds every crate with the
//! union of the features any crate asks for, so a crate that forgets a
//! feature it uses still compiles there. Checking each crate on its own,
//! with its default features, catches that.

use std::path::Path;

/// The package names of `crates/*` and of the library packages under
/// `apps/` (those with a `src/lib.rs`; an app binary is checked by the
/// workspace build), sorted.
pub fn library_crates(workspace: &Path) -> Result<Vec<String>, String> {
    let mut names = packages_in(&workspace.join("crates"), false)?;
    names.extend(packages_in(&workspace.join("apps"), true)?);
    names.sort();
    Ok(names)
}

/// The package names of the directories in `dir`; with `libraries_only`,
/// only those with a `src/lib.rs`.
fn packages_in(dir: &Path, libraries_only: bool) -> Result<Vec<String>, String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
    let mut names = Vec::new();
    for entry in entries {
        let package = entry
            .map_err(|error| format!("cannot list {}: {error}", dir.display()))?
            .path();
        let manifest = package.join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        if libraries_only && !package.join("src/lib.rs").is_file() {
            continue;
        }
        let name = package_name(&text)
            .ok_or_else(|| format!("no package name in {}", manifest.display()))?;
        names.push(name);
    }
    Ok(names)
}

/// The `name` of a manifest's `[package]` table.
fn package_name(manifest: &str) -> Option<String> {
    let package = manifest.split("[package]").nth(1)?;
    let table = package.split("\n[").next()?;
    table.lines().find_map(|line| {
        let value = line.trim().strip_prefix("name")?.trim().strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_package_name() {
        let manifest = "[package]\nname = \"pulse-core\"\nversion.workspace = true\n\n[dependencies]\nname = \"x\"\n";
        assert_eq!(package_name(manifest).as_deref(), Some("pulse-core"));
        assert_eq!(package_name("[workspace]\nmembers = []\n"), None);
    }

    #[test]
    fn lists_every_library_crate() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let crates = library_crates(&workspace).unwrap();
        assert!(crates.contains(&"pulse-core".to_owned()), "{crates:?}");
        assert!(crates.contains(&"pulse-email".to_owned()), "{crates:?}");
        assert!(!crates.contains(&"xtask".to_owned()));
        assert!(crates.contains(&"pulse-ui".to_owned()), "{crates:?}");
        assert!(!crates.contains(&"pulse-client".to_owned()), "{crates:?}");
    }
}
