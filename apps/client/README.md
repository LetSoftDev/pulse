# pulse-client

Pulse for macOS (ADR 0012): the binary `pulse`. It starts `pulse-runtime`
and opens the Dioxus desktop window (WKWebView) with `pulse-ui` in it.
It holds no screens and no rules of its own: it finds the folders, starts
the runtime (or picks the start-error screen), saves files into Downloads,
opens attachments in other apps, stays in the menu bar while the window is
closed, and stops the runtime when Pulse quits.

- **Navigation:** the WebView loads nothing but Pulse's page and the
  sandboxed frame of a shown original (`about:srcdoc`, `about:blank`;
  `src/navigation.rs`). `dioxus-desktop` itself opens `http(s)` and
  `mailto` links in the system browser or mail app (ADR 0014).
- **Opening files:** only documents and media
  (`pulse_ui::view::files::opens_safely`, checked again here) are
  written, each into its own random folder under
  `~/Library/Caches/pulse-open-files` (0700, the file 0600;
  `src/open_files.rs`), and handed to `/usr/bin/open`. That folder is
  emptied when Pulse starts and when it quits. Every file Pulse
  writes, there or in Downloads, is tagged `com.apple.quarantine`
  through `/usr/bin/xattr` (`src/quarantine.rs`), so Gatekeeper and
  Office treat it as downloaded; opening fails if tagging fails.
- **Pasting files:** Dioxus reports a paste without its files, so
  `src/paste.js` (run in Pulse's own page, never in an original's frame)
  reads them and `src/paste.rs` hands them to the open composer. No test
  covers the system clipboard: after changing it, paste a screenshot, a
  file copied in Finder, plain text, a few cells of a table and a picture
  copied from a web page.
- **Printing:** `src/print.rs` loads the document into a web view of its own,
  hidden in the window, without scripts, and shows macOS's print sheet
  (ADR 0014). No test covers it: after changing it, print a long message, a
  newsletter with a dark background and one with remote pictures, and save
  each as a PDF.
- **Menu bar and Dock:** `src/menu.rs` builds the menu bar in the
  system's language and again whenever the app's language changes; its own
  commands (*New Chat* ⌘N, *Search* ⌘F, the *Chat* menu, …) go to the
  UI, which decides what they do (`pulse-ui`, `src/app/menu_commands.rs`).
  With the window closed they bring it back, but those for the open chat do
  nothing. The page gets a key first and the menu bar only what it leaves
  alone: a handler of the page must let the keys of the menu pass
  (`view::keys::is_plain`). The Dock icon shows the number of
  unread messages. Neither can be tested headless: after
  changing them, try the keys, also while the cursor is in the message
  field, and a language change in a window.
- **Without the window (ADR 0030):** closing it only hides it
  (`src/main_window.rs`). `src/background.rs` watches the core and
  `src/system_side.rs` keeps the menu bar icon (`src/tray.rs`, its blinking dot
  `src/blink.rs`), the Dock, the words of notifications and the launch agent
  (`src/login_item.rs`) up to date, and `src/notice_responses.rs` carries out
  the buttons of notifications. None of this may wait for the UI, which
  stands still while nobody sees its page. After a change, try in Pulse.app: close the window (also in full
  screen) and have a message come in: the dot blinks until it is read, and stands
  still with *Reduce motion* in the system settings; open the window from the
  icon, the Dock and a notification; *Quit* from the icon; log out and in with the switch on and
  off. To see a start at login without logging out:
  `open -g target/bundle/Pulse.app --args --at-login`. The launch agent names
  the Pulse.app that ran last: after trying one from `target/`, start the
  installed one again. `cargo run` and `PULSE_DATA_DIR` never touch it, so the
  switch does nothing there.
- **Deleting all data (U34):** *Delete all data on this Mac…* runs
  `PulseRuntime::wipe` on a plain thread (`src/wipe.rs`; the runtime and
  the log guard sit in one slot shared by the close handler and the
  wipe). The runtime keeps running after the wipe, since the window's
  tasks run on it, and quitting shuts it down. The master key goes too unless `PULSE_DATA_DIR` is set.
  Then the opened files and the launch agent, then, once the log is closed, the
  `pulse.YYYY-MM-DD.log` files (only those); WebKit's own folders
  and cookies (`~/Library/Caches/<id>/WebKit`, `~/Library/WebKit/<id>`,
  `~/Library/HTTPStorages/<id>` and `<id>.binarycookies` there, no link
  followed; `src/local_data.rs`) are deleted last, when the window is
  gone. `<id>` is this run's: `dev.letsoft.pulse` inside Pulse.app,
  the executable's name (`pulse`) otherwise.

- **May depend on:** `pulse-ui`, `pulse-runtime`, `pulse-core` (types
  and ports only, such as `Clock`), and on macOS `dioxus-desktop`. It is the only crate that links a renderer.
- **Must not:** talk to the core other than through the `Pulse` facade
  that `pulse-runtime` builds, or import protocol, SQL or crypto crates.
- **Assets:** the window's stylesheet, with the bundled Inter font
  (OFL 1.1), comes from `pulse_ui::style::stylesheet()`; see
  `apps/ui/README.md`. The app icon is `assets/icon/pulse.icns`, drawn
  from `pulse.svg` and, below 48 px, `pulse-small.svg`; the menu bar icons
  `tray.png` and `tray-unread.png` come from the SVG files of the same names
  (`cargo xtask icon`).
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
then (ADR 0010): macOS delivers them only to an app with a bundle
identifier.

## Run as an app (`Pulse.app`)

```sh
cargo xtask bundle              # optimised; --debug builds faster
open target/bundle/Pulse.app
```

`cargo xtask bundle` builds this crate, without this Mac's folder names in
the binary, and writes
`target/bundle/Pulse.app` (`Contents/Info.plist`, `Contents/MacOS/pulse`,
the icon in `Contents/Resources`; identifier `dev.letsoft.pulse`, version
from Cargo, macOS 12.3 or later). It never starts the app; `open` does.
Real notifications work only from the bundle; macOS asks for permission
to show them the first time the app starts. Clicking one opens its
conversation; the system's side of that cannot be tested headless, so
after changing it try a click with Pulse open on another chat, with its
window minimized (also for the "N new messages" notice: more than three
at once), and with Pulse quit. Try the buttons the same way (ADR 0032):
*Reply*, *Mark as read* and *Archive* with the window closed, and with
Pulse quit.

- **Default mail app** (ADR 0033, `src/default_mail.rs`): cannot be tested
  headless either. In the built app press *Use Pulse* in Settings, then
  open a `mailto:` link in a browser with Pulse open, with its window
  closed, and with Pulse quit. Set the mail app you use again afterwards.

- **Contacts** (ADR 0037, `crates/contacts`): in the built app turn on *Names and photos
  from Contacts* in Settings and answer the question of macOS. Check a name and a photo in
  the chat list and in a notification, then change the card in Contacts and come back after
  a minute. Refuse it once too (System Settings, *Privacy & Security*): the switch says so.

- **App lock** (ADR 0041, `src/app_lock.rs`, `src/in_use.rs`): only a person can answer macOS.
  In the built app turn on *Lock Pulse* in Settings and answer with Touch ID, then once with
  the password and once with *Cancel*. Lock with ⌘L, and by waiting a minute; moving the
  mouse, typing and scrolling must each keep Pulse open. Close the window with a chat open, wait until
  the lock has closed and open the window: the lock screen must be there at once, without
  a glimpse of the chat. Let the Mac sleep for longer than the time. Start Pulse anew: nothing
  but the lock screen, and a new message is only "New message". Press *Unlock*, close the window
  while macOS asks, answer, wait for the lock and open the window: no glimpse of the chat either.
  Press ⌘P on an original with a slow picture, then ⌘L: no print window may come. Press ⌘Z on the
  lock screen: what you were writing must be the same afterwards.

- **Reactions** (ADR 0038): with an account at Gmail, put an emoji on a message of yours from
  Gmail's web page and see it on the message; then put one from Pulse and see that Gmail
  shows it on the message, not as a mail.

- **Signing:** the bundle is signed ad hoc (`codesign -s -`, which comes
  with macOS), so it runs on the Mac that built it and nowhere else.
  Developer ID signing and notarization come later. Without `codesign`,
  or with `--no-sign`, the bundle is left unsigned.
- **Keychain:** the bundle's signature differs from the `cargo run`
  binary's, and an ad-hoc signature changes with every build, so the
  first keychain access from a new build may ask to *Allow* Pulse once.
- **Same data:** the bundle and `cargo run` use the same folders
  (found from `HOME`, not from where the binary is), so they share the
  data, the logs and the keychain entries. `PULSE_DATA_DIR` does not reach
  an app started with `open`.

## Test

```sh
cargo test -p pulse-client
```

The tests cover the pure parts (folders, the start-error mapping, saving
without overwriting, the opened-files folder, the quarantine command, what
a wipe deletes (log names, WebKit folders under a temporary home), the
navigation policy); they open no window and never run `open` or
`xattr` (the tagger and the launcher are recording fakes). The screens are tested
headless in `pulse-ui` and can be looked at with `cargo xtask preview`.
