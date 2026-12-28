# 0010. Desktop notifications through macOS UserNotifications

- Status: Accepted
- Date: 2026-12-18

## Context

The specification (§2.2) has a `Notifier` port for desktop notifications:
new mail and sends that failed. The workspace forbids `unsafe` code, and
the first desktop build is macOS (Linux and Windows have no desktop build
in this iteration). A notice shows a person's name and the start of a
message, which is mail content leaving Pulse's encrypted storage.

## Options

1. **The UserNotifications framework through the `objc2` bindings**
   (`objc2-user-notifications`, generated from Apple's headers). The calls
   Pulse needs are marked safe in the bindings, so no `unsafe` is written
   in Pulse. The framework needs an app bundle: outside one,
   `currentNotificationCenter` raises an Objective-C exception that aborts
   the process.
2. **`notify-rust` / `mac-notification-sys`.** Uses the deprecated
   `NSUserNotification`, makes an unbundled binary post as another app by
   swapping the bundle id (`com.apple.Finder` by default) and blocks about
   two seconds per notice.
3. **`osascript -e 'display notification …'`.** A process per notice, the
   notice belongs to Script Editor, and the text would pass through a
   command line.
4. **Our own FFI.** Needs `unsafe`, which the workspace forbids.
5. `user-notify` was also looked at: LGPL, not allowed by `deny.toml`.

## Decision

Option 1, in a new adapter crate `pulse-notifications` that depends only on
`pulse-core`:

- **The core decides, the adapter words and shows.** `NoticeService` reads
  the settings (content level, one switch per category) and builds a
  `Notice` whose hidden fields are already `None`. The adapter only turns
  it into a title and body (`render`, `NoticeTexts`) and hands it over.
- **Only inside an app bundle.** The adapter checks `NSBundle.mainBundle`
  (path ends in `.app`, bundle id present) before any framework call;
  otherwise every notice is dropped. `cargo run` and tests show none.
- **Permission is asked once, when the notifier is created at app start**,
  for alerts only, without waiting for the answer. Pulse keeps no copy of
  the answer: every notice is handed over and macOS drops it while
  notifications are off, so turning them on in System Settings applies
  without a restart.
- **Never wait for the system.** `notify` returns as soon as the request
  is handed over; a failure is logged at `debug` without its text. A
  notice must never hold up sync or sending.
- **One notice per conversation.** The request identifier is the
  conversation id, so a newer notice replaces the older one of the same
  chat. More than three new messages at once become one "N new messages"
  notice with no content.
- Text is cut to one line (title 100, body 200 characters). Control
  characters (Cc), line and paragraph separators (Zl, Zp) and format
  characters (Cf: zero-width, joiners, bidirectional marks, overrides
  and isolates, the byte-order mark, tag characters) become spaces, so a
  crafted name cannot break the line, hide words or reorder the text
  around it. The Cf list is explicit (Unicode 15.1), with no table crate.

## Consequences

- No notices when Pulse runs outside a bundle; real delivery is checked
  with the M3 app bundle.
- One permission prompt at the bundled app's first start.
- **macOS stores delivered notices in its own database, outside Pulse's
  encryption.** By default a notice holds the sender's name and the start
  of the text (the user's choice); the content setting (sender only, or
  nothing) limits what is stored. The threat model records this.
- The deprecated `NSUserNotification` API and bundle-id tricks are
  avoided.
- Other desktop platforms get their own module in this crate when they
  get a desktop build; until then `DesktopNotifier` drops notices there.

## Update (2026-12-19)

A click on a notice now opens its conversation, through a delegate class
that needs `unsafe` (ADR 0015). The identifier described above is what
leads back to the conversation.
