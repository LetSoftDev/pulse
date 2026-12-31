# pulse-device-owner

Asks whether the person at this Mac is its owner: the `OwnerCheck` port of `pulse-core`
(ADR 0041).

- **What it does:** `SystemOwnerCheck` has macOS ask for Touch ID or the password of the Mac,
  in a window of the system's own. The answer is yes, no, or that this Mac has no password.
  Pulse sees neither the fingerprint nor the password.
- **What it does not decide:** when Pulse locks and what an answer opens. That is
  `AppLockService` in the core.
- **May depend on:** `pulse-core`, `async-trait`, `tokio` (a one-shot channel); on macOS the
  `objc2` bindings (`objc2`, `objc2-foundation`, `block2`).
- **Must not:** keep or log an answer, take anything but a clear yes for a yes, use the
  network, or use `unsafe` outside `src/macos/framework.rs`. That file declares the few methods
  of the LocalAuthentication framework that Pulse calls. It is one of the three exceptions in
  the workspace; `crates/notifications/tests/unsafe_stays_here.rs` fails on any other.
- **Other systems:** nothing can ask there yet (`src/other.rs`), so the lock cannot be turned
  on.
- **Tests:** `cargo test -p pulse-device-owner`. They never ask: the question would come up on
  the screen of whoever runs them. The question itself is checked by hand
  (`apps/client/README.md`).
