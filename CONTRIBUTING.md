# Contributing to Pulse

Thank you for helping! Pulse optimises for one thing above all: **a new
contributor can understand a change, make it safely and get it reviewed
quickly.** Please read [`docs/ENGINEERING.md`](docs/ENGINEERING.md) — those
rules are binding for every change.

## Getting started

1. Install Rust with [rustup](https://rustup.rs); the repository pins the
   toolchain (Rust 1.100.1) in `rust-toolchain.toml`, and `rustup` installs
   it on the first `cargo` command. ADR 0006 says when it moves.
2. `cargo test --workspace` — must pass offline, without Docker.
3. `cargo install --locked cargo-deny` once, then `cargo xtask ci` runs the
   exact checks CI runs: format, clippy, tests, rustdoc (warnings are
   errors) and cargo-deny.

## Making a change

1. Open or pick an issue; for larger changes discuss the approach first.
2. Branch from `main`. Keep the PR focused on one change.
3. Write the test first; every bug fix comes with a test that failed before.
4. Run `cargo xtask ci` until it is green.
5. User-visible change? Add a line to `CHANGELOG.md` under *Unreleased*.
6. Architectural change (new crate, new dependency edge, new storage
   format)? Add an ADR in `docs/adr/` and update `docs/ENGINEERING.md` §1 if
   the dependency rules change.
7. Commit messages follow [Conventional Commits](https://www.conventionalcommits.org):
   `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`.

## Where things live

- Each crate has a `README.md` saying what it does, what it may depend on and
  how to test it. Start there.
- Domain words (`Account`, `Conversation`, `Message`, `OutboxJob`…) mean the
  same thing everywhere; see `crates/core/src/model`.
- Ports (traits) live in `crates/core/src/ports`. A new adapter implements a
  port and runs the matching contract tests from `pulse-core`'s `testing`
  feature.

## Never commit

Real mail, real addresses (use `*.example` domains), credentials, tokens or
keys — not even in tests or fixtures.
