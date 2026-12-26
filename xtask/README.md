# xtask

Project chores, run with `cargo xtask <task>` (alias in `.cargo/config.toml`).
xtask itself needs only `cargo` (build prerequisites for the workspace are
in the root `README.md`); tools a task needs (`cargo-deny`) are named with an
install hint when missing.

| Task | What it runs |
|---|---|
| `ci` | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --all-features`, `cargo deny check` — exactly what CI runs |
| `test-integration` | the `#[ignore]`d tests against GreenMail and GnuPG (needs Docker), without the keychain and timing ones |
| `bench` | times the everyday actions on 10 000 stored messages in a release build (AC-06); not part of `ci` |
| `preview` | every screen of the client as static HTML in `target/preview/` |
| `bundle [--debug] [--no-sign]` | `target/bundle/Pulse.app`, signed ad hoc with `codesign`; never started (see `apps/client/README.md`) |
| `icon` | redraws `apps/client/assets/icon/pulse.icns` from the SVG files next to it (macOS only; commit the result) |

May depend on: `std` only. Must not depend on Pulse crates.
