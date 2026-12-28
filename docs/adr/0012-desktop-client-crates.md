# 0012. Desktop client: a headless UI crate and a thin macOS binary

- Status: Accepted
- Date: 2026-12-19

## Context

The client (spec §8) is Dioxus in a WebView. Dioxus's desktop renderer
(`dioxus-desktop`: `wry`/`tao`) links the platform WebView: WKWebView on
macOS, WebKitGTK on Linux. CI runs `cargo xtask ci` on Linux, where
WebKitGTK is not installed, and `cargo test --workspace` must pass on a
fresh clone with no display. The UI's logic (dates, the timeline, form
validation, the composer, how events refresh screens) must be unit
tested, and its screens must be checkable against the design without
opening a window. ENGINEERING §1 says the UI talks to the core only
through the `Pulse` facade.

## Options

1. **One crate, lib + bin, renderer gated by `cfg`.** Simple layout, but
   nothing stops the screens from reaching `pulse-runtime`, the window or
   the file system, and the lib's tests still compile the renderer on
   macOS.
2. **Two crates: `pulse-ui` without a renderer, `pulse-client` with it.**
3. **No WebView** (`dioxus-native`/Blitz): not stable yet.

## Decision

Option 2.

- **`apps/ui` (`pulse-ui`)** depends on `pulse-core` and on Dioxus
  *without a renderer* (`dioxus` with `macro`, `html`, `signals`,
  `hooks`; no default features: no devtools, no Dioxus logger, since
  Pulse installs its own subscriber). It holds the tokens, i18n, view
  logic, components, screens and the containers that call the facade.
  It builds and tests on every platform. Components and screens are
  rendered to HTML with `dioxus-ssr` in tests and by
  `cargo xtask preview`; containers run in a headless `VirtualDom` over
  `pulse_core::testing::FakeCore`.
- **`apps/client` (`pulse-client`)**, the binary `pulse`, depends on
  `pulse-ui`, `pulse-runtime` (and may use `pulse-core`) and, under
  `[target.'cfg(target_os = "macos")'.dependencies]` only,
  `dioxus-desktop`. Elsewhere `main` says the desktop app is macOS-only
  for now. It is the only crate that links a renderer.
- **Dioxus 0.7.10**, pinned with `=` for `dioxus`, `dioxus-desktop` and
  `dioxus-ssr` (they move in lockstep); 0.8 is alpha. `dioxus-desktop`
  needs its `tokio_runtime` feature (0.7.10 does not compile without it).
- **One tokio runtime.** `PulseRuntime::start` builds it before the
  window. The client enters its handle and calls
  `launch_virtual_dom`, which then uses that handle instead of building
  its own; Dioxus tasks are polled on the main thread with Pulse's
  runtime as their context. When the event loop ends (`LoopDestroyed`),
  the client shuts Pulse down from a new thread: inside the entered
  handle `shutdown` would skip the outbox's grace period.
- **No asset pipeline.** The CSS is embedded with `include_str!` into the
  window's custom head; contributors need no `dx` CLI. `cargo run -p
  pulse-client` starts the app. The design tokens live in
  `apps/ui/assets/tokens.css` (the spec first said `apps/client`; they
  belong with the components that use them).

## Consequences

- Linux CI never builds a WebView; the UI's tests run everywhere.
- `pulse-ui` cannot reach the runtime, the window or the file system:
  the client passes a `Clock`, the time zone, the system language and a
  `Platform` (saving to Downloads, window focus).
- `dioxus-desktop` brings `image` with its default codecs (an AV1 encoder,
  `rav1e`), `rfd`, `muda`, `tray-icon` and `tungstenite` with
  `native-tls`; features are additive, so they cannot be dropped. A clean
  build takes a few minutes more.
- **The edit socket.** Dioxus 0.7 desktop sends every DOM edit to the
  WebView over a WebSocket on `127.0.0.1` (random port), and both sides
  prove a random key in the handshake (`dioxus-desktop/src/edits.rs`).
  Rendered mail text therefore crosses a loopback socket. Another local
  process can connect to the port but receives nothing without the key,
  and loopback traffic is not readable by other unprivileged processes.
  It never leaves the machine. Recorded in the threat model. **Accepted
  by the project owner (2026-12-18).**
- `dioxus-desktop` logs a whole IPC event body (input values) at
  `error` when it fails to parse one; `init_logging` turns the Dioxus,
  `wry` and `tao` targets off (ENGINEERING §2).
- `cargo deny` ignores two unmaintained advisories with no
  vulnerability: `proc-macro-error` (via `glib`/`gtk`, the Linux backend
  of `wry`/`tao`/`muda`, which Pulse does not build) and `paste` (via
  `image` → `ravif` → `rav1e`). Both ignores confirmed by the project
  owner (2026-12-18).
- The macOS `.app` bundle (needed for notifications and signing) is M3.2:
  it needs a bundling tool or a hand-written bundle step. Done in M3.2
  as a hand-written step; see the update below.

## Update (M3.2, 2026-12-19)

- **The bundle exists.** `cargo xtask bundle [--release] [--no-sign]`
  (`xtask/src/bundle.rs`) builds `pulse-client` and writes
  `target/bundle/Pulse.app`: `Contents/Info.plist` from a tested
  function, `Contents/MacOS/pulse` (0755) and an empty
  `Contents/Resources` (no icon yet). Identifier `dev.letsoft.pulse`
  (chosen 2026-12-28; `com.letsoft.pulse` before, never released); name
  *Pulse*, version from Cargo, `LSMinimumSystemVersion` 12.3 (WebKit's
  `:has()`), `NSHighResolutionCapable`. It is signed **ad hoc** with the
  `codesign -s -` that ships with macOS (skipped with `--no-sign` or
  when `codesign` is missing), so it runs only on the Mac that built it;
  Developer ID signing and notarization are later (the project owner's
  decision, 2026-12-18). No new tool is needed. The task never starts the app.
  `LSFileQuarantineEnabled` is not set: it would tag Pulse's database and
  logs too; the client tags the files it hands to other apps itself
  (ADR 0014). An ad-hoc signature changes with every build, so the first
  keychain access from a new build may ask to *Allow* Pulse once.
- **Notification clicks are not routed** (superseded by ADR 0015 on
  2026-12-19: a click opens its conversation). Clicking a notice brings
  Pulse to the front (the macOS default) but does not open its
  conversation. Routing it needs a `UNUserNotificationCenterDelegate`,
  an Objective-C class defined with `objc2::define_class!` (`unsafe impl`
  blocks, selector promises, an `unsafe` `msg_send!`): unsafe code by
  intent, which ENGINEERING §5 forbids. Deferred until the project agrees
  to an exception (ADR 0015); a safe heuristic (compare the delivered
  notices with the ones Pulse posted when the window gains focus) is the
  alternative.
- **Inter is bundled** (`d5e7bee`): Inter 4.1, the roman variable font
  (OFL 1.1, `apps/ui/assets/fonts/`), embedded in the stylesheet as a
  woff2 `data:` URL, since the WebView has no asset server; the system
  font stays the fallback. `pulse-ui` gains `base64` for it.
- `pulse-client` now also names `pulse-core` as a dependency (it was
  already allowed above: "may use `pulse-core`"), for the `Clock` port
  that dates the quarantine tags, and `tempfile` moves from a
  dev-dependency to a dependency (the opened-files folders).
- `pulse-client` names `wry` only for its `devtools` feature (2026-12-23):
  `dioxus-desktop` 0.7 does not compile in release builds without it. The
  inspector stays off there. `cargo xtask ci` checks the release build, so
  this cannot go unnoticed again.
- File dialogs (2026-12-28): `dioxus-desktop` 0.7.10 asks macOS for the extension
  `*` when an input has no `accept`, so no file can be chosen, and gives several
  files in reverse. `apps/ui/src/view/picked.rs` makes up for both; every input
  for files needs an `accept`. To be looked at when Dioxus moves.
