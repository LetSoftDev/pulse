# pulse-client

Pulse for macOS (ADR 0012): the binary `pulse`. It starts `pulse-runtime`
and opens the Dioxus desktop window (WKWebView) with `pulse-ui` in it.
It holds no screens and no rules of its own: it finds the folders, starts
the runtime (or picks the start-error screen), saves files into Downloads,
opens attachments in other apps and stops the runtime when the window
closes.

- **Navigation:** the WebView loads nothing but Pulse's page and the
  sandboxed frame of a shown original (`about:srcdoc`, `about:blank`;
  `src/navigation.rs`). `dioxus-desktop` itself opens `http(s)` and
  `mailto` links in the system browser or mail app (ADR 0014).
- **Opening files:** only documents and media
  (`pulse_ui::view::files::opens_safely`, checked again here) are
  written, each into its own random folder under
  `~/Library/Caches/pulse-open-files` (0700, the file 0600;
  `src/open_files.rs`), and handed to `/usr/bin/open`. That folder is
  emptied when Pulse starts and when the window closes. Every file Pulse
  writes, there or in Downloads, is tagged `com.apple.quarantine`
  through `/usr/bin/xattr` (`src/quarantine.rs`), so Gatekeeper and
  Office treat it as downloaded; opening fails if tagging fails.

- **May depend on:** `pulse-ui`, `pulse-runtime`, `pulse-core` (types
  and ports only, such as `Clock`), and on macOS `dioxus-desktop`. It is the only crate that links a renderer.
- **Must not:** talk to the core other than through the `Pulse` facade
  that `pulse-runtime` builds, or import protocol, SQL or crypto crates.
- **Assets:** the window's stylesheet, with the bundled Inter font
  (OFL 1.1), comes from `pulse_ui::style::stylesheet()`; see
  `apps/ui/README.md`.
- **Other platforms:** the binary prints that the desktop app is
  macOS-only for now; the workspace still builds and tests there.

## Run

```sh
cargo run -p pulse-client
```

No other tool is needed (no `dx`). The window opens at 1200×800. Data
lives in `~/Library/Application Support/Pulse`, logs in
`~/Library/Logs/Pulse`, saved files go to `~/Downloads` (never
overwriting). To try a fresh profile without touching your data:

```sh
PULSE_DATA_DIR=/tmp/pulse-dev cargo run -p pulse-client
```

The master key and account secrets are kept in the login keychain. A
plain `cargo run` is not an app bundle, so Pulse shows no notifications
then; the `.app` bundle comes in M3.2.

## Test

```sh
cargo test -p pulse-client
```

The tests cover the pure parts (folders, the start-error mapping, saving
without overwriting, the opened-files folder, the quarantine command, the
navigation policy); they open no window and never run `open` or
`xattr` (the tagger and the launcher are recording fakes). The screens are tested
headless in `pulse-ui` and can be looked at with `cargo xtask preview`.
