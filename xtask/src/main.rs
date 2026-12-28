//! Project chores for contributors: `cargo xtask <task>`.
//!
//! - `ci` — exactly what CI runs: format check, clippy, tests, each
//!   library crate's tests compiled on its own, a release check of the
//!   client, rustdoc, cargo-deny.
//! - `test-integration` — the `#[ignore]`d tests against a GreenMail
//!   container (Docker required). Tests that need the macOS login
//!   keychain (`real_keychain`) are skipped: run them by hand.
//! - `bench` — the everyday actions timed on 10 000 stored messages.
//! - `preview` — every screen of the desktop client rendered to static
//!   HTML in `target/preview/` (open `index.html`); no window is opened.
//! - `bundle [--debug] [--no-sign]` — `target/bundle/Pulse.app`, ad-hoc
//!   signed; it is never run (start it with `open`).
//! - `icon` — redraws the app icon from its SVG files (macOS only).
//!
//! See `docs/ENGINEERING.md` §7.

mod bundle;
mod gnupg;
mod greenmail;
mod icon;
#[cfg(test)]
mod lockfile;
mod packages;

use std::path::Path;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (task, options) = match args.split_first() {
        Some((task, options)) => (Some(task.as_str()), options),
        None => (None, &[][..]),
    };
    let result = match task {
        Some("ci") => ci(),
        Some("test-integration") => test_integration(),
        Some("bench") => bench(),
        Some("preview") => preview(),
        Some("bundle") => bundle(options),
        Some("icon") => icon::run(),
        _ => {
            eprintln!("usage: cargo xtask <ci|test-integration|bench|preview|bundle|icon>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the same checks as CI, in the same order.
fn ci() -> Result<(), String> {
    // Checked first so a contributor without cargo-deny gets the hint at once,
    // not after minutes of clippy and tests.
    let deny_installed = Command::new("cargo")
        .args(["deny", "--version"])
        .output()
        .is_ok_and(|output| output.status.success());
    if !deny_installed {
        return Err("cargo-deny is not installed: run `cargo install --locked cargo-deny`".into());
    }
    run("cargo", &["fmt", "--all", "--check"])?;
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run("cargo", &["test", "--workspace", "--all-features"])?;
    // One crate at a time, default features: a feature a crate uses but
    // does not ask for is hidden by unification in the workspace build.
    // Without the tests too: their dev-dependencies hide it as well.
    // `check` only, so it costs seconds, not another test build.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for name in packages::library_crates(&workspace)? {
        run("cargo", &["check", "--quiet", "-p", &name])?;
        run("cargo", &["check", "--quiet", "--tests", "-p", &name])?;
    }
    // Some dependencies have code for release builds only.
    run(
        "cargo",
        &["check", "--quiet", "--release", "-p", "pulse-client"],
    )?;
    // Broken intra-doc links and malformed doc comments are warnings in
    // rustdoc; `missing_docs` alone does not catch them.
    run_with_env(
        "cargo",
        &["doc", "--workspace", "--no-deps", "--all-features"],
        &[("RUSTDOCFLAGS", "-D warnings")],
    )?;
    run("cargo", &["deny", "check"])
}

/// Builds the GnuPG image, starts GreenMail, runs every ignored test except
/// the keychain and timing (`bench_`) ones, and removes the container (also
/// when the tests fail).
fn test_integration() -> Result<(), String> {
    let gnupg = gnupg::build_image()?;
    let greenmail = greenmail::GreenMail::start()?;
    let mut env: Vec<(&str, &str)> = greenmail
        .env
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    env.push(("PULSE_GNUPG_IMAGE", &gnupg));
    run_with_env(
        "cargo",
        &[
            "test",
            "--workspace",
            "--all-features",
            "--",
            "--ignored",
            "--skip",
            "real_keychain",
            "--skip",
            "bench_",
            // GreenMail drops connections when a mailbox is used by two
            // tests at once (its own race, seen in 2 of 72 runs).
            "--test-threads=1",
        ],
        &env,
    )
}

/// Times the everyday actions on 10 000 stored messages (AC-06) in an
/// optimised build. Not part of `ci`: the result depends on the machine.
fn bench() -> Result<(), String> {
    run(
        "cargo",
        &[
            "test",
            "--release",
            "-p",
            "pulse-runtime",
            "--test",
            "performance",
            "--",
            "--ignored",
            "--nocapture",
        ],
    )
}

/// Renders the client's screens to `target/preview/` (ADR 0012).
fn preview() -> Result<(), String> {
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target")
        .join("preview");
    let out = out.to_str().ok_or("the target path is not UTF-8")?;
    run(
        "cargo",
        &[
            "run",
            "--quiet",
            "-p",
            "pulse-ui",
            "--example",
            "preview",
            "--",
            out,
        ],
    )
}

/// `bundle [--debug] [--no-sign]`.
fn bundle(options: &[String]) -> Result<(), String> {
    let mut release = true;
    let mut sign = true;
    for option in options {
        match option.as_str() {
            "--debug" => release = false,
            "--no-sign" => sign = false,
            other => {
                return Err(format!(
                    "unknown option `{other}`: cargo xtask bundle [--debug] [--no-sign]"
                ));
            }
        }
    }
    bundle::run(release, sign)
}

/// Runs a command, echoing it first, and fails if it exits unsuccessfully.
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    run_with_env(program, args, &[])
}

/// Like [`run`], with extra environment variables for the command.
fn run_with_env(program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<(), String> {
    let shown_env: String = env
        .iter()
        .map(|(name, value)| format!("{name}=\"{value}\" "))
        .collect();
    eprintln!("$ {shown_env}{program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .status()
        .map_err(|error| format!("cannot start `{program}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` failed", args.join(" ")))
    }
}
