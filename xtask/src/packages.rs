//! The workspace's library crates, for the per-crate check in `ci`.
//!
//! `cargo test --workspace --all-features` builds every crate with the
//! union of the features any crate asks for, so a crate that forgets a
//! feature it uses still compiles there. Checking each crate on its own,
//! with its default features, catches that.

use std::path::Path;

/// The package names of `crates/*`, sorted.
pub fn library_crates(workspace: &Path) -> Result<Vec<String>, String> {
    let dir = workspace.join("crates");
    let entries = std::fs::read_dir(&dir)
        .map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
    let mut names = Vec::new();
    for entry in entries {
        let manifest = entry
            .map_err(|error| format!("cannot list {}: {error}", dir.display()))?
            .path()
            .join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let name = package_name(&text)
            .ok_or_else(|| format!("no package name in {}", manifest.display()))?;
        names.push(name);
    }
    names.sort();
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
    }
}
