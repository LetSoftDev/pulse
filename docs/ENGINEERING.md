# Pulse engineering rules

Pulse is an open-source project. **The top priority of every change is that a
new contributor can understand it, change it safely and review it quickly.**
When a rule here conflicts with speed or cleverness, the rule wins. A change
that breaks these rules is not done, even if it works.

These rules are binding for humans and AI agents alike. Change them only by
a pull request that edits this file and explains why (link an ADR if the change
is architectural).

## 1. Architecture: ports and adapters

```
apps/client (Dioxus UI) ──► runtime (composition root) ──► adapters ──► core
                         └─► core (types + Pulse facade trait)
```

- `crates/core` is the domain: entities, rules, use cases, **ports** (traits),
  events. It has **no** I/O dependencies: no network, no SQL, no filesystem,
  no UI. `tokio` is allowed only with the `sync` feature (channels, locks);
  core never spawns tasks or uses timers — that goes through the
  `WorkerControl` and `Clock` ports.
- Adapter crates (`email-engine`, `storage`, `search`, `authentication`,
  `notifications`, `contacts`, `device-owner`, `sync-engine`, `mime-parser`, `crypto`, `openpgp`) implement
  core ports.
  Adapters depend on `core`, **never on each other**. The only allowed
  adapter→adapter edges are listed here:
  - `storage → crypto` (key derivation for SQLCipher and blob encryption,
    and the passphrase envelope of export files, ADR 0013)
  - `search → storage` (FTS5 lives inside the encrypted database)

  `pulse-email` and `pulse-auth` depend only on `pulse-core` (M2.2); TLS
  setup is repeated in each rather than shared through a new edge.
  `pulse-notifications` depends only on `pulse-core` (M2.4), and so do
  `pulse-openpgp`, `pulse-contacts` (ADR 0037) and `pulse-device-owner`
  (ADR 0041).
- `crates/e2e-tests` (package `pulse-e2e`, tests only, never published or
  depended on) is the one non-adapter crate allowed to depend on every
  workspace crate: it wires the real adapters together for end-to-end tests
  against GreenMail. Adapters never take each other as dev-dependencies;
  such tests go there.
- `crates/runtime` (package `pulse-runtime`) is the only place that wires
  adapters together and owns background tasks. It is not an adapter: it
  depends on every adapter crate (besides `pulse-e2e`, the only crate that
  does), holds no business rules, and is the one place that reads the
  system clock (`SystemClock`), builds the tokio runtime and installs the
  log subscriber and panic hook.
- `apps/client` talks to the core **only** through the `Pulse` facade
  (commands, queries returning view DTOs, and a `CoreEvent` stream). The UI
  never imports protocol, SQL or crypto crates.
- The client is two crates (ADR 0012): `apps/ui` (`pulse-ui`: screens,
  components, tokens, i18n, view logic; no renderer) depends only on
  `pulse-core`; `apps/client` (`pulse-client`, the `pulse` binary)
  depends on `pulse-ui` and `pulse-runtime` (it may add `pulse-core`), and is the only
  crate that links a renderer (`dioxus-desktop`, macOS only).
- Commercial modules (Business, AI gateway, billing) live in separate
  repositories and plug in through traits. The open client must build and run
  without them and without any Letsoft server.

Adding a new dependency edge between workspace crates requires updating this
section in the same PR.

## 2. The data boundary (never negotiable)

Letsoft must never receive mail content, names, addresses, contacts, passwords,
OAuth tokens, keys or corporate data — see the technical specification,
sections 04–05. In code this means:

- The Personal client makes **no** network calls to Letsoft.
- No telemetry. Logs are local only.
- Addresses, subjects, bodies, header values, folder and host names, tokens
  and keys never reach `tracing` in the clear: a type that holds them gets a
  hand-written redacting `Debug` impl (with a test), or wraps the value in
  `Redacted<T>`. Never `{:?}` a type that holds them without one.
- In log fields, record domain types with `?` (their redacting `Debug`),
  never `%` (`Display`, which shows the plain value for the UI).
- Secrets live in the OS keychain (or an Argon2id-protected fallback), never
  in the database, config files, logs or test fixtures.

## 3. Code organisation

- One responsibility per file. A file over ~400 lines, or a function over ~60
  lines, is a signal to split; justify it in review if you don't.
- `lib.rs` declares modules and re-exports the public API. Logic does not live
  in `lib.rs` or `mod.rs`.
- Every crate has a `README.md`: purpose, what it may depend on, what it
  must not do, how to test it.
- Public items have doc comments (`missing_docs` is enabled). Explain *why*
  in comments, not *what*.
- Prefer plain functions and data over traits; introduce a trait only for a
  port or a real second implementation.
- Names follow the domain language of the spec: `Account`, `Contact`,
  `Conversation`, `Message`, `Attachment`, `OutboxJob`.

## 4. Errors

- Library crates define their errors with `thiserror`; one error enum per
  crate (or per clear sub-area), with context in variants.
- `anyhow` is allowed only in `apps/` and `xtask/`.
- No `unwrap()`/`expect()` in library code outside tests, except for invariants
  documented in the `expect` message.
- Errors crossing the facade are mapped to `CoreError` categories (Network,
  Auth, Storage, Protocol, Validation, NotFound) so the UI can show a clear
  message and action.

## 5. Safety and security

- `unsafe_code = "forbid"` workspace-wide. Three approved exceptions: the
  Objective-C class in `crates/notifications/src/macos/delegate.rs`
  (ADR 0015), the declared methods of the Contacts framework in
  `crates/contacts/src/macos/framework.rs` (ADR 0037) and those of
  LocalAuthentication in `crates/device-owner/src/macos/framework.rs`
  (ADR 0041). Their `unsafe` sits
  inside `objc2` macros the lint does not see. A test (`crates/notifications/tests/unsafe_stays_here.rs`) fails on
  `unsafe` in any other file; a new exception needs its own ADR.
- Use vetted crates for cryptography (RustCrypto, SQLCipher, rPGP — ADR
  0024); never invent primitives. Keys are zeroized on drop.
- HTML from mail is sanitized; scripts and remote images are off by default.
- Attachment names are sanitized; paths are never built from untrusted input
  without validation.
- Synthetic data only in fixtures and tests — never real mail or addresses
  (use `*.example` domains).

## 6. Testing

- `cargo test` must pass on a fresh clone with no network and no Docker.
- Core logic is tested against in-memory fakes of the ports, provided by
  `pulse-core` behind the `testing` feature. Reuse them; do not write
  private fakes.
- Parsers are tested with `.eml` fixtures in `crates/<crate>/tests/fixtures/`.
- Tests that need a real IMAP/SMTP server use Docker and are `#[ignore]`d;
  run them with `cargo xtask test-integration`.
- Every bug fix comes with a test that failed before the fix.

## 7. Tooling and workflow

- Toolchain is pinned in `rust-toolchain.toml`; shared settings live in the
  workspace `Cargo.toml` (`[workspace.package]`, `[workspace.dependencies]`,
  `[workspace.lints]`). Crates inherit them; don't override per crate.
- One entry point for chores: `cargo xtask <task>` (`ci`,
  `test-integration`, `bench`: timings on 10 000 messages, `preview`:
  every screen rendered to static HTML in
  `target/preview/`). Contributors need nothing but `cargo` and a C
  compiler (plus OpenSSL headers on Linux for SQLCipher — ADR 0002).
- `cargo xtask ci` = `fmt --check`, `clippy -D warnings`, tests, `cargo doc`
  with `-D warnings`, `cargo deny`.
  CI runs the same command. A PR is mergeable only when it is green.
- New dependencies: prefer well-maintained crates with MPL-2.0-compatible
  licenses; `cargo deny` enforces the allowlist. Add them to
  `[workspace.dependencies]`, not to a single crate.
- Commits follow Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`,
  `test:`, `chore:`). Keep PRs small and focused on one change.
- User-visible changes get a line in `CHANGELOG.md` (Keep a Changelog).
- Architectural decisions get an ADR in `docs/adr/NNNN-title.md`.

## 8. UI (apps/client)

- Colors, type, spacing and radii come from design tokens (CSS variables
  in `apps/ui/assets/tokens.css`); no raw hex values in components. A
  test (`apps/ui/tests/no_raw_colors.rs`) fails on `#hex`, `rgb(` or
  `rgba(` anywhere else in the UI's CSS or Rust. Light, dark and system
  themes.
- Components are small and reusable (`ChatRow`, `Bubble`, `Composer`,
  `FileCard`, …). Screens compose components; they hold no business logic.
- All user-facing strings go through the i18n keys (en, ru); no hard-coded
  copy in components.
- Accessibility: real buttons/inputs/labels, visible focus, 4.5:1 text
  contrast, icon-only buttons have labels.
- Visual identity is Pulse's own (concept F, Duo logo). Do not copy other
  messengers' look.
