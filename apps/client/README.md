# pulse-client

Pulse for macOS (ADR 0012): the binary `pulse`. It starts `pulse-runtime`
and opens the Dioxus desktop window (WKWebView) with `pulse-ui` in it.
It holds no screens and no rules of its own.

- **May depend on:** `pulse-ui`, `pulse-core`, `pulse-runtime`, and on
  macOS `dioxus-desktop`. It is the only crate that links a renderer.
- **Must not:** talk to the core other than through the `Pulse` facade
  that `pulse-runtime` builds, or import protocol, SQL or crypto crates.
- **Other platforms:** the binary prints that the desktop app is
  macOS-only for now; the workspace still builds and tests there.
