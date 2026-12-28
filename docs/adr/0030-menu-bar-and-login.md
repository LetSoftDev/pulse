# 0030. Pulse in the menu bar and at login

Status: accepted, 2026-12-28. Builds on [0012](0012-desktop-client-crates.md),
[0014](0014-showing-original-html.md) and
[0015](0015-notification-click-delegate.md).

## Context

Pulse got mail only while its window was open. The project owner asked for a
switch, on by default, that starts Pulse at login, and for an icon in the menu
bar that shows whether there is new mail.

An icon is of use only if Pulse runs on when its window is closed. There a
problem showed up: `dioxus-desktop` waits for the page to confirm each change
before it runs any task of the UI again, and WebKit slows down a page nobody
sees. In a test program with a hidden window the UI stood still for as long as it
was watched, while work sent to the main queue ran at once.

## Decision

- **Closing the window hides it.** Pulse quits with ⌘Q, with *Quit* in the menu of
  the icon, and after a wipe. If Pulse could not start, closing the window quits:
  there is nothing to run on. Both *Quit* items are Pulse's own: macOS's ends the app
  with the page still there, after its folders were deleted (ADR 0014). Logging out
  and *Quit* in the Dock still do.
- **What macOS shows does not come from the UI.** A task of the client
  (`background.rs`) reads the unread messages, the language and the switch through
  the `Pulse` facade after each event, and `system_side.rs` passes them on to the
  menu bar, the Dock and the notifications on the main queue (`dispatch2`, already
  part of `dioxus-desktop`). For this the core has an event of its own,
  `SettingsChanged`.
- **The icon** is the logo in the colour of the menu bar: without its dot when
  nothing is unread in *Chats*, with it otherwise. It counts what the Dock
  counts. Its menu gives the number, never a name or a text: a menu bar is seen in
  every shared screen.
- **The dot blinks softly** while there are new messages: it fades and comes back
  within 1.6 seconds, then rests for two (`blink.rs`). It never goes altogether, or a
  glance could miss it, and stands still where the user asked macOS for less motion.
  The images are made once. In a test program with a hidden window the steps came
  evenly, at about 1.3% of one processor core with a rest of 1.4 seconds, against 2.5%
  when each image was made anew. Without new messages no timer runs.
- **At login** macOS reads a launch agent,
  `~/Library/LaunchAgents/dev.letsoft.pulse.plist`, that runs
  `/usr/bin/open -g Pulse.app --args --at-login`. Through `open` there is never a
  second Pulse beside one that macOS brought back itself. With the argument Pulse
  starts without its window and does not come to the front.
- **macOS does not reopen Pulse at login itself** (`disableRelaunchOnLogin`), as it
  does with apps that ran at logout: that would bring the window, and Pulse even
  with the switch off.
- **The file is checked at every start,** and written again only if it differs, so
  an app that was moved is found and macOS does not announce it each time. It goes
  when the switch is turned off and with a wipe.
- **Only an app with a place of its own** gets one: not `cargo run`, not an app that
  macOS runs from a random folder because it was just downloaded, and not with
  `PULSE_DATA_DIR`, which the agent would not know of.

## Alternatives

- **`SMAppService`,** Apple's newer way: needs macOS 13 (Pulse runs on 12.3), another
  crate and `unsafe` code.
- **A small helper without a window** that watches for mail: two programs over one
  encrypted database, and one more to sign and update.
- **Quitting with the window, as before:** the icon would be gone when it is needed.
- **Keeping the page awake** instead of going around it: rests on private settings of
  WebKit.
- **Core Animation for the dot,** which would cost less: a second image above the
  icon, whose colour and clicks would have to match the menu bar's, and another
  crate.

## Consequences

- What was cleaned up when the window closed is cleaned up when Pulse quits: opened
  attachments and what WebKit keeps of loaded pictures may now lie on the disk for
  days (threat model).
- Nothing that has to work without the window may be an effect or a task of the UI.
- Somebody who removes Pulse by dragging it to the bin leaves the launch agent
  behind; `open` then finds no app, and nothing happens.
- From macOS 13 on the system says that Pulse was added to the login items, and the
  user can turn it off there too. Pulse's switch does not know of that.
- macOS may slow down the timers of an app without a window. Mail that a server
  announces itself (IMAP IDLE) does not wait for a timer.
- If macOS ends the process of the hidden page to free memory, the window is empty
  when it is opened again and Pulse has to be restarted; mail and notifications go
  on. `dioxus-desktop` 0.7.10 does not tell of it, though `wry` could.
- No test covers the icon, the window and a real login: `apps/client/README.md` says
  what to try.
