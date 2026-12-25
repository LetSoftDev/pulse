# pulse-notifications

Desktop notifications: the `Notifier` port of `pulse-core` (spec §2.2,
ADR 0010).

- **What it does:** `render` words a `Notice` (`NoticeTexts`, English by
  default) and cuts it to one short line each, with control and
  bidirectional characters replaced. `DesktopNotifier` reads the words
  from a `SharedNoticeTexts` for each notice (the app keeps a clone and
  sets the table of the user's language whenever it changes, so a
  language switch applies to the next notice), hands the notice to the
  system and returns without waiting.
  On macOS that is the UserNotifications framework, only inside an app
  bundle (outside one the framework would abort the process); permission
  is asked once when the notifier is created, and macOS itself drops
  notices while they are off, so turning them on applies at once.
  Elsewhere notices are dropped (no desktop build yet).
  `withdraw_all` removes Pulse's delivered and pending notices (the
  wipe calls it, so no notice quotes deleted mail).
  A click on a notice calls the app's `OnNoticeClick` with the notice's
  conversation (read back from the notice's identifier; `None` for the
  notices that only count, "N new messages" and "N reminders"), also when the click started Pulse; macOS
  itself brings the app to the front.
- **What it does not decide:** whether a notice is shown and what it may
  say. `NoticeService` in the core applies the user's settings and leaves
  hidden fields out, so this crate cannot show more than the user chose.
- **May depend on:** `pulse-core`, `async-trait`, `tracing`; on macOS the
  `objc2` bindings (`objc2`, `objc2-foundation`,
  `objc2-user-notifications`, `block2`).
- **Must not:** log notice text, wait for the system, or use `unsafe`
  outside `src/macos/delegate.rs`. That file defines the Objective-C
  class macOS reports clicks to, the one exception in the workspace
  (ADR 0015); `tests/unsafe_stays_here.rs` fails on `unsafe` anywhere
  else in the repository.
- **Privacy:** macOS keeps delivered notices in its own database, outside
  Pulse's encryption; the content setting (sender and text / sender only
  / nothing) is how the user limits that (threat model). Deleting all
  local data withdraws them.
- **Tests:** `cargo test -p pulse-notifications`. Real delivery and real
  clicks need the app bundle (`cargo xtask bundle`) and are checked by
  hand (`apps/client/README.md`).
