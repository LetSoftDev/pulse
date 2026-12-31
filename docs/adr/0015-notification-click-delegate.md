# 0015. One `unsafe` file: the notification click delegate

- Status: Accepted (the exception was approved by the project owner, 2026-12-19)
- Date: 2026-12-19

## Context

Clicking a notification should open its conversation. macOS reports the
click only to a `UNUserNotificationCenterDelegate`, which must be an
Objective-C class. Defining one takes promises the Rust compiler cannot
check (`unsafe`), and ENGINEERING §5 forbids `unsafe` in the workspace.

## Options

1. **A delegate class defined with `objc2::define_class!`.** Exact: macOS
   says which notice was clicked, also when the click started Pulse.
   Needs `unsafe`.
2. **A heuristic without `unsafe`**: when the window gains focus, compare
   the delivered notices with the ones Pulse posted and open the missing
   one. A notice the user dismissed looks the same as a clicked one, so
   the wrong chat can open.
3. **Leave it**: a click only brings Pulse to the front.

## Decision

Option 1, kept as small as it can be:

- All `unsafe` is in `crates/notifications/src/macos/delegate.rs`: the
  class, its one method and its `new`. Each has a `SAFETY` comment. The
  class has no fields, so it needs no hand-written `unsafe` initializer;
  the callback lives in a `OnceLock` beside it (a process has one
  notification center, with one delegate).
- **The workspace keeps `unsafe_code = "forbid"`, in this crate too.** The
  compiler does not apply that lint to `unsafe` consumed by another
  crate's macro, so the file compiles under it, and any hand-written
  `unsafe` block is still an error. That gap would also hide `unsafe`
  macros elsewhere, so `crates/notifications/tests/unsafe_stays_here.rs`
  fails on `unsafe` in any other Rust file of the repository.
- The notice's identifier already carries the conversation id (ADR 0010),
  and macOS returns it with the click. Nothing else is stored or parsed:
  an identifier without one (the "N new messages" notice) is reported as
  a click with no conversation, so the app still shows its window.
- The path is `NoticeDelegate` → `OnNoticeClick` (a callback given to
  `Adapters::system`) → a `watch` channel made by the client →
  `Platform::notice_clicks` → the UI opens the conversation. The channel
  keeps the last click, so one made before the window exists is not lost.
- No core port: a click is a request to the UI, not a rule of the domain.

## Consequences

- The delegate must be set before the app's event loop starts
  (`Adapters::system` runs before it), or macOS drops the click that
  started Pulse.
- The delegate is never freed: the center holds it weakly and it has to
  live as long as the process.
- A real click cannot be tested headless (the framework aborts outside an
  app bundle). Tests cover the class registration, the identifier mapping
  and everything from the callback on; the rest is checked by hand
  (`apps/client/README.md`).
- Another `unsafe` file needs its own ADR and a change to that test.

## Update (2026-12-29)

Notices have buttons now ([0032](0032-notification-buttons.md)). `OnNoticeClick` became
`OnNoticeResponse`; clicks take the path described above.

## Update (2026-12-31)

There is a second `unsafe` file, for reading the address book
([0037](0037-names-from-the-address-book.md)). The test names both.
