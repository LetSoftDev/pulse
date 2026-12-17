//! Project chores for contributors: `cargo xtask <task>`.
//!
//! - `ci` — exactly what CI runs: format check, clippy, tests, cargo-deny.
//! - `test-integration` — the `#[ignore]`d tests (Docker mail server,
//!   performance smoke tests).
//!
//! See `docs/ENGINEERING.md` §7.

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    let result = match task.as_deref() {
        Some("ci") => ci(),
        Some("test-integration") => run(
            "cargo",
            &["test", "--workspace", "--all-features", "--", "--ignored"],
        ),
        _ => {
            eprintln!("usage: cargo xtask <ci|test-integration>");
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
    run("cargo", &["deny", "check"])
}

/// Runs a command, echoing it first, and fails if it exits unsuccessfully.
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    eprintln!("$ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("cannot start `{program}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` failed", args.join(" ")))
    }
}
