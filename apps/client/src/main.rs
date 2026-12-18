//! Pulse for macOS: starts `pulse-runtime` and opens the desktop window
//! with `pulse-ui` in it (ADR 0012).

fn main() -> std::process::ExitCode {
    eprintln!(
        "Pulse {}: the desktop app is not wired up yet",
        env!("CARGO_PKG_VERSION")
    );
    std::process::ExitCode::FAILURE
}
