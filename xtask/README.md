# xtask

Project chores, run with `cargo xtask <task>` (alias in `.cargo/config.toml`).
xtask itself needs only `cargo` (build prerequisites for the workspace are
in the root `README.md`); tools a task needs (`cargo-deny`) are named with an
install hint when missing.

| Task | What it runs |
|---|---|
| `ci` | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --all-features`, `cargo deny check` — exactly what CI runs |
| `test-integration` | the `#[ignore]`d tests (mail-server tests need Docker) |
| `preview` | every screen of the client as static HTML in `target/preview/` |
| `bundle [--release] [--no-sign]` | `target/bundle/Pulse.app`, signed ad hoc with `codesign`; never started (see `apps/client/README.md`) |

May depend on: `std` only. Must not depend on Pulse crates.
