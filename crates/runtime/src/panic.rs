//! What a panic logs.

/// Replaces the default panic hook with one that logs only where the
/// panic happened (`file:line`), at `error`.
///
/// The payload is never written: a panic message may hold mail content
/// or an address (`docs/ENGINEERING.md` §2). The default hook would print
/// it to stderr, so it is replaced, not wrapped. Call it once, after
/// [`init_logging`](crate::init_logging).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map_or_else(
            || "an unknown place".to_owned(),
            |at| format!("{}:{}", short_path(at.file()), at.line()),
        );
        tracing::error!(%location, "panicked");
    }));
}

/// Code directories a source path is cut at.
const CODE_DIRS: [&str; 4] = ["src", "tests", "benches", "examples"];

/// `file` from its crate's directory on (`tokio-1.54.0/src/runtime/park.rs`,
/// `runtime/src/panic.rs`), or only its name: a dependency's path is
/// absolute and runs through the home directory, which names the OS user.
fn short_path(file: &str) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let code_dir = parts.iter().rposition(|part| CODE_DIRS.contains(part));
    let from = match code_dir {
        Some(0) => 0,
        Some(at) => at - 1,
        None => parts.len().saturating_sub(1),
    };
    parts[from..].join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_location_keeps_its_crate_and_drops_the_home_directory() {
        let cases = [
            (
                "/Users/someone/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.54.0/src/runtime/park.rs",
                "tokio-1.54.0/src/runtime/park.rs",
            ),
            (
                "/home/someone/pulse/crates/runtime/src/panic.rs",
                "runtime/src/panic.rs",
            ),
            (
                "crates/runtime/tests/logging.rs",
                "runtime/tests/logging.rs",
            ),
            (
                "C:\\Users\\someone\\pulse\\crates\\core\\src\\lib.rs",
                "core/src/lib.rs",
            ),
            ("src/main.rs", "src/main.rs"),
            ("/Users/someone/build.rs", "build.rs"),
        ];
        for (file, shown) in cases {
            assert_eq!(short_path(file), shown, "{file}");
            assert!(!short_path(file).contains("someone"), "{file}");
        }
    }
}
