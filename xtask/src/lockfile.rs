//! Checks on `Cargo.lock`, run by `cargo test` (and so by `cargo xtask
//! ci`).
//!
//! "Show original" budgets the tree `html5ever` builds before `ammonia`
//! builds the same tree again (ADR 0014): that holds only while
//! `pulse-mime` and `ammonia` use the same `html5ever`. Both are pinned in
//! the workspace manifest; this test catches an update of one without the
//! other. Other `html5ever` versions may be in the lock file (`wry`'s, for
//! its Linux and Android HTML path, which macOS does not build).

/// The version of `dependency` that the package `package` uses, as
/// `lock` (the text of a `Cargo.lock`) records it.
/// `None` if there is no such package, or it does not depend on it.
fn dependency_version(lock: &str, package: &str, dependency: &str) -> Option<String> {
    let packages: Vec<Package<'_>> = lock
        .split("[[package]]")
        .skip(1)
        .map(Package::read)
        .collect();
    let user = packages.iter().find(|p| p.name == package)?;
    // An entry is `name`, `name version` or `name version (source)`: the
    // version is written only when the lock file has several.
    let entry = user
        .dependencies
        .iter()
        .find(|entry| entry.split(' ').next() == Some(dependency))?;
    match entry.split(' ').nth(1) {
        Some(version) => Some(version.to_owned()),
        None => {
            let mut named = packages.iter().filter(|p| p.name == dependency);
            let only = named.next()?;
            named.next().is_none().then(|| only.version.to_owned())
        }
    }
}

/// One `[[package]]` table of a lock file, as far as the check needs.
struct Package<'a> {
    name: &'a str,
    version: &'a str,
    dependencies: Vec<&'a str>,
}

impl<'a> Package<'a> {
    /// Reads the table text after a `[[package]]` line.
    fn read(table: &'a str) -> Self {
        let field = |key: &str| {
            table
                .lines()
                .find_map(|line| line.strip_prefix(key)?.trim().strip_prefix('='))
                .map_or("", |value| value.trim().trim_matches('"'))
        };
        let dependencies = table
            .split_once("dependencies = [")
            .and_then(|(_, rest)| rest.split_once(']'))
            .map(|(list, _)| {
                list.lines()
                    .map(|line| line.trim().trim_end_matches(',').trim_matches('"'))
                    .filter(|entry| !entry.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            name: field("name"),
            version: field("version"),
            dependencies,
        }
    }
}

/// `Ok` when `pulse-mime` and `ammonia` use the same `html5ever`.
fn html5ever_matches_ammonia(lock: &str) -> Result<(), String> {
    let ours = dependency_version(lock, "pulse-mime", "html5ever")
        .ok_or("pulse-mime does not use html5ever")?;
    let theirs =
        dependency_version(lock, "ammonia", "html5ever").ok_or("ammonia does not use html5ever")?;
    if ours == theirs {
        Ok(())
    } else {
        Err(format!(
            "pulse-mime uses html5ever {ours}, ammonia {theirs}: pin html5ever to ammonia's version"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two `html5ever`s, as with `wry`; a dependency listed without a
    /// version is the only package of that name.
    const LOCK: &str = r#"
version = 4

[[package]]
name = "ammonia"
version = "4.2.6"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = [
 "html5ever 0.40.1",
 "maplit",
]

[[package]]
name = "html5ever"
version = "0.29.1"

[[package]]
name = "html5ever"
version = "0.40.1"

[[package]]
name = "maplit"
version = "1.0.2"

[[package]]
name = "pulse-mime"
version = "0.1.0"
dependencies = [
 "ammonia",
 "html5ever 0.40.1",
]

[[package]]
name = "wry"
version = "0.53.5"
dependencies = [
 "html5ever 0.29.1",
]
"#;

    #[test]
    fn reads_the_version_a_package_uses() {
        let version = |package, dependency| dependency_version(LOCK, package, dependency);
        assert_eq!(
            version("pulse-mime", "html5ever").as_deref(),
            Some("0.40.1")
        );
        assert_eq!(version("wry", "html5ever").as_deref(), Some("0.29.1"));
        assert_eq!(version("ammonia", "maplit").as_deref(), Some("1.0.2"));
        assert_eq!(version("pulse-mime", "ammonia").as_deref(), Some("4.2.6"));
        assert_eq!(version("wry", "maplit"), None);
        assert_eq!(version("no-such-package", "html5ever"), None);
    }

    #[test]
    fn a_different_html5ever_is_caught() {
        assert_eq!(html5ever_matches_ammonia(LOCK), Ok(()));
        let moved = LOCK.replacen(" \"html5ever 0.40.1\",\n]", " \"html5ever 0.29.1\",\n]", 1);
        let error = html5ever_matches_ammonia(&moved).unwrap_err();
        assert!(error.contains("ammonia 0.40.1"), "{error}");
    }

    #[test]
    fn html5ever_matches_ammonia_in_the_lock_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.lock");
        let lock = std::fs::read_to_string(&path).unwrap();
        assert_eq!(html5ever_matches_ammonia(&lock), Ok(()));
    }
}
