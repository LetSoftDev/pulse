# 0041. The app lock

- Status: Accepted (the third `unsafe` file was approved by the project owner, 2026-12-31)
- Date: 2026-12-31

Builds on [0010](0010-desktop-notifications.md), [0015](0015-notification-click-delegate.md),
[0030](0030-menu-bar-and-login.md) and [0037](0037-names-from-the-address-book.md).

## Context

An unlocked Mac that somebody else uses for a minute shows all mail. Users of mail and chat
programs ask for a lock of the app itself.

## Decision

### A screen, not encryption

*Settings → General → Lock Pulse*, off by default. Pulse locks when it starts, after 1, 5, 15
or 60 minutes without use, and with *Lock Pulse* (⌘L). It then shows its logo and *Unlock*.

The lock keeps out people at the screen. The database is encrypted with or without it, and
its key stays in the keychain: Pulse must go on receiving mail and sending what is due while
it is locked. So the lock does not stop somebody who knows the password of the Mac, nor a
program that runs as the user.

### macOS asks, there is no password of our own

Touch ID, or the password of the Mac (`LAPolicyDeviceOwnerAuthentication`). A password of
Pulse's own would have to be stored, could be forgotten, and would then need a way around it.
The same question stands before the setting changes, in either direction; otherwise anybody
could turn the lock off, or lock the owner in with a longer wait.

A Mac without a password has nothing to ask for. The lock cannot be turned on there. If
the password was removed later, Pulse opens and says that nothing was checked: refusing would
keep the owner out of their mail for good. Only the system's answer "no password is set" counts
for that; any other failure keeps the lock closed.

The setting is a row of its own beside `Settings`. `update_settings` cannot change it, and the
export file leaves it out: neither may be a way around the question. A value that cannot be
read does not mean "off": Pulse starts locked and the owner can choose again.

### While it is locked

- **The window** has nothing of the mail in it if Pulse was not unlocked since it started: no
  chat has been read. Later the app stays behind the lock screen, hidden and out of reach, so that text being
  written, a sign-in in the browser or an export goes on. Nothing counts as read there, menu
  commands do nothing, and `mailto:` links and clicked notifications wait.
- **A closed window** needs help. Its UI stands still until it is open again (ADR 0030) and would
  come back with the mail on it. So the client counts the time, handles ⌘L and takes the mail
  off the page itself, with an attribute of its own (`data-locked`). Before a window shows, and when
  it gets the focus, it checks the time once more: no timer runs while the Mac sleeps.
- **Work under way** ends without showing anything: a print window or a file for another app that
  was asked for before does not open.
- **Notifications** say that something came, not from whom, and have no buttons. Those already
  shown are withdrawn, also when Pulse quits with the lock on. Of a button pressed just before,
  nothing is done; a reply is kept as a draft, and the user is told.
- **The number of unread messages** stays in the menu bar and on the Dock icon.

Use is a key, a scroll, a click or the mouse moving over Pulse, of which the core learns only that it
happened. The time is that of the clock on the wall, so it also runs while the Mac sleeps.

### The third `unsafe` file

LocalAuthentication is an Objective-C framework. As with Contacts (ADR 0037), the few methods
are declared in one file, `crates/device-owner/src/macos/framework.rs`, with a `SAFETY` comment
each and no `unsafe` blocks. The generated bindings would be one more dependency whose
methods are `unsafe` to call. The answer comes with an error object as a raw pointer, which only
an `unsafe` block could read; Pulse therefore asks *before* whether macOS can ask, which gives the
reason safely, and takes only yes or no from the answer.
`crates/notifications/tests/unsafe_stays_here.rs` names exactly three files.

The adapter is its own crate, `pulse-device-owner`, which depends only on `pulse-core`.

## Consequences

- What is outside the page is not covered: an already open print or file window of macOS, a file opened
  in another app, a window of the Dock showing the last picture of a minimised Pulse.
- Pulse looks at the clock every five seconds. After the Mac wakes with Pulse's window in the
  background, the mail can be seen for that long.
- Files dropped on a locked Pulse are ignored.
- Scrolling inside the frame of an original without moving the mouse is not noticed as use.
- Touch ID cannot be tested without a person; tests use `FakeOwnerCheck`, and
  `apps/client/README.md` lists the checks by hand.
- Any other `unsafe` file still needs its own ADR and a change to that test.
