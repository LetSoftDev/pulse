# 0014. Showing original HTML: a budgeted tree, `ammonia`, and a sandboxed frame

- Status: Accepted
- Date: 2026-12-19

## Context

The chat shows each message as text (spec §3.2); *Show original* shows
the message as its sender wrote it, which for most mail is HTML. That
HTML is hostile input: it can carry scripts and event handlers, remote
images and stylesheets that tell the sender when and where the mail was
read, links to other apps' URL schemes, forms and frames.

Two findings from milestone 2.1 shape the design:

- **Tree builders amplify.** `html5ever` (what `ammonia` uses) builds a
  whole tree before anything is cleaned, and some HTML makes that tree
  huge or slow for its size: open formatting elements are copied with
  their attributes after every closed block (43 KiB made 4 million
  elements and 900 MB), repeated `<html a=…>` merges attributes in
  quadratic time, stray end tags and comments hide nesting. No cheap
  check of the text predicts it. Ingest therefore never runs an HTML
  parser (only linear passes); *Show original* has to.
- **The WebView has a privileged channel.** The page runs in
  `dioxus-desktop`'s WKWebView, whose main frame can post IPC messages
  to the app (`window.ipc`, `window.webkit.messageHandlers`). Mail
  markup must never run script in a frame that can reach it.

## Options

1. **Show text only** (the M3.1 state). Safe, but the original is what
   the user asks for when the text extraction is not enough.
2. **Sanitize only.** One layer: any sanitizer bug is script in the app.
3. **A sanitizer whose input is bounded first, and a sandboxed,
   CSP-locked frame**, each layer enough on its own to stop scripts and
   remote loads.
4. **A separate WebView or process for originals.** More isolation, but
   `dioxus-desktop` gives no second WebView without new platform code.

## Decision

Option 3.

- **Facade.** `Pulse::original_message(message, RemoteImages) ->
  OriginalView`: `Html(CleanHtml)` (cleaned HTML and the count of remote
  images left out), `Text` (a message with no stored HTML: its new text,
  then its quote), or `Omitted` (the HTML was over the 2 MiB storage
  limit: offer *Save original*). Nothing is fetched from the server.
  HTML too complex to clean is `Validation`, and the UI offers *Save
  original* instead. `CleanHtml` and `OriginalView` have redacting
  `Debug`.
- **Bounded tree first** (`crates/mime-parser/src/html_budget.rs` and
  `html_tree.rs`, `html_sink.rs`, `html_reparse.rs`, `html_write.rs`).
  The HTML is parsed once with `html5ever` as `ammonia` parses it (a
  fragment in a `<div>`) into Pulse's own arena tree, through a sink that
  charges a budget as it builds: at most 200 000 elements (copies
  included), 16 MiB of names and attributes, 1 000 000 units of tree
  work (attribute merges, adoption moves, and the comparisons `ammonia`'s
  own reparse of the result will make), and 1 s, checked every 256 bytes
  fed. Past any of them the HTML is refused. Within budget the tree is
  written back out as well-formed HTML without recursion (comments and
  `<template>` contents dropped), and only that goes to `ammonia`. The
  budget bounds the memory of both trees, so no watchdog thread is
  needed; the time limit bounds the CPU. It runs on the blocking pool.
- **`ammonia` 4.2.7 policy** (`crates/mime-parser/src/sanitize.rs`):
  - tags: `ammonia`'s defaults (no `script`, `style`, `form`, frames,
    `object`, `meta`, `link`, `base`) plus `font` and `tfoot`;
    `script`, `style`, `title` and `noscript` removed with their content;
  - attributes: `ammonia`'s defaults plus `style`, `dir`, `align`,
    `valign`, `width`, `height`, `bgcolor`, `color`, `border`,
    `cellpadding`, `cellspacing`, `nowrap`; `face` and `size` on `font`;
    `background` on table elements; no `id` or `class`;
  - `style` keeps only an allow-list of 64 CSS properties, none of which
    takes a URL (colours, fonts, text, margins, padding, borders without
    `border-image`, sizes, `display`, alignment, white space, direction,
    `list-style-type`); `background`, `background-image`,
    `list-style-image`, `content`, `cursor` and `border-image*` go;
  - links: `http`, `https`, `mailto` only, `rel="noopener noreferrer"`,
    relative URLs removed (`UrlRelative::Deny`);
  - images (`img src` and the table `background` attribute): `http` and
    `https` only, and only with `RemoteImages::Allowed`; otherwise
    removed and counted. `cid:` images: see "Embedded pictures" below;
    `data:` images were never stored;
  - every URL's scheme is checked again after removing all ASCII
    control and space characters (`java\tscript:` and the like).
- **Pinned versions**: `ammonia = "=4.2.7"` and
  `html5ever = "=0.40.1"`, the one `ammonia` uses, so the tree Pulse
  budgets is the tree `ammonia` builds. An xtask test
  (`xtask/src/lockfile.rs`, run by `cargo test`) reads `Cargo.lock` and
  fails when `pulse-mime` and `ammonia` use different `html5ever`
  versions.
- **The sandboxed frame** (`apps/ui/src/screens/original.rs`,
  `apps/ui/src/view/original.rs`). The pane over the conversation
  (*Back*, *Load remote images* with the count, *Save original*) shows
  the document in `iframe { sandbox: "", srcdoc }`. `sandbox` is a
  literal attribute of the template (`dioxus-html` has no typed one), so
  it is in place before `srcdoc` is set; empty means every restriction
  on: no scripts, a unique origin, no popups, no top navigation, no
  forms. The document starts with Pulse's own head: a charset, a CSP
  `<meta>`, and `color-scheme: light`. The CSP is
  `default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'`
  and, after *Load remote images*,
  `default-src 'none'; img-src data: https:; upgrade-insecure-requests; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'`
  (only `img-src` changes, and an `http:` picture is asked for over
  `https:`, so nobody on the way sees which mail is read; no `script-src`, so `default-src 'none'`
  forbids scripts). Text originals are escaped into a `pre`.
- **Navigation.** The client's handler (`apps/client/src/navigation.rs`)
  allows only `about:srcdoc` and `about:blank`. `dioxus-desktop` 0.7.10
  decides two cases before asking it: its own first `dioxus://` load is
  allowed, and every `http:`, `https:` or `mailto:` navigation is opened
  in the system browser or mail app and cancelled. So a link in an
  original leaves Pulse only on the user's click, in the browser; every
  other scheme (`file:`, `zoommtg:`, `javascript:`, `data:`) is refused.
- **Remote images per message, on request**: blocked by default;
  *Load remote images* asks the core again with `Allowed` for this
  message, this time. Since 2026-12-22 the user can also choose it for a
  sender: see "Remembered senders" below.
- **Spike evidence** (headless WKWebView with a logging local HTTP
  server): in an `<iframe sandbox="" srcdoc>` no script or handler of the
  frame ran, so it cannot reach the IPC handlers (wry injects
  `window.ipc` into the main frame only); with the CSP no request reached
  the server, without it the image, the CSS background and the
  stylesheet were all fetched. The three layers are independent.
- **Opening attachments in other apps** (same concern: hostile content
  leaving Pulse's control; `apps/client/src/open_files.rs`,
  `quarantine.rs`, `platform.rs`). Not a facade method: the UI combines
  `attachment_content` with `Platform::open_file`.
  - *Open* is offered only for an allow-list of documents and media
    (`pulse_ui::view::files::opens_safely`: pdf, png, jpg, jpeg, gif,
    heic, webp, tiff, bmp, txt, csv, rtf, docx, xlsx, pptx, pages,
    numbers, mp3, m4a, wav, mp4, mov), since `open` would
    run a `.command`, `.terminal`, `.app` or script without a Gatekeeper
    prompt. No legacy macro-capable Office formats, no OpenDocument
    formats (macros; LibreOffice ignores quarantine), no `.key` (also a
    private-key extension), no HTML, SVG, archives or unknown types;
    those are only downloaded. The client checks the list again.
  - The file is written 0600 (`create_new`, sanitized name) into its
    own random 0700 folder under `~/Library/Caches/pulse-open-files`
    (created 0700 or tightened; a symlink or non-folder is refused). That
    folder is a sibling of WebKit's own `Caches/<id>` folders, never their
    parent, and is outside Time Machine like every `Caches` folder.
  - It is tagged `com.apple.quarantine` (`0081;<hex time>;Pulse;`) with
    `/usr/bin/xattr` run without a shell, so Gatekeeper and Office's
    Protected View treat it as downloaded; opening fails closed if the
    tag fails. Then `/usr/bin/open <path>` (no shell, absolute path).
    Files saved to Downloads are tagged too; there a failed tag keeps
    the file and logs only the error kind.
  - The folder is emptied once Pulse holds its data lock at start, and
    when Pulse quits (until 2026-12-28 when the window closed, ADR 0030). The bundle does not set
    `LSFileQuarantineEnabled` (it would tag Pulse's database and logs).

## Tracking pictures (added 2026-12-31)

Newsletters carry pictures that nobody is meant to see: they tell the sender that, when and
from where the mail was opened. **They are never loaded**, not after *Load remote images* and
not for a remembered sender. The pane counts them: "12 remote images aren't shown, 3 of them
trackers."

`pulse-mime` (`trackers.rs`) finds them while it writes the cleaned tree: an `img` from
`http(s)` that is one or two pixels large, or that is hidden, itself or inside something
not displayed. It looks at the attributes and at `style`; stylesheets are removed anyway.

- **No list of tracking hosts**: it would be out of date from the first day, and has to come
  from somewhere.
- **Pulse never says that a message has no trackers.** An ordinary picture with an address of
  its own tells the sender as much. That is why images stay blocked until the user asks.
- A picture that a newsletter hides on wide screens, to show it on phones, counts as one
  too. Nothing is lost, as it would not be seen.
- Not recognised, so loaded with the others: the `background` picture of a tiny table, a
  picture in a box without a size, and one whose `style` is written to mislead.

## Remembered senders (added 2026-12-22)

*Always load from …* remembers the choice for one sender address in one
account (`image_senders`, `ImageSenderRepo`). *Stop loading*, in the same
place, takes it back; so does *Remove* in Settings, *Remote images*, which
needs no message opened (opening one loads its images first).

- **Off until chosen**, and never offered for the account's own address:
  such mail is the user's own, or forged.
- **`From` is not proven.** Pulse does not check SPF, DKIM or DMARC, so
  somebody who forges a remembered address learns when that mail's
  original is opened, and from which network. Their image URLs are also
  requested, whatever host they name, one in the user's own network
  included. The frame stays as locked as after *Load remote images*,
  which has the same reach, but there the user decides per message.
  Trusting the
  server's `Authentication-Results` header would close this, and needs
  care of its own (which server wrote it).
- **The address is the message's sender as Pulse files it**: the first
  valid `From` address, else the `Sender` header.
- **Fails closed**: a choice that cannot be read counts as "ask first",
  one that cannot be saved loads nothing, and *Stop loading* blocks the
  open original at once. The choice is read on the database's writer
  connection, so a choice still being taken back is seen.
- **The whole address, not its domain**: a domain can be a mail host
  shared by strangers.
- The choice goes with its account and is not in export files.

## Embedded pictures (added 2026-12-22)

M3.2 removed `cid:` images: the parts were not there. They are now
fetched and shown.

- **Loaded without asking.** They come from the user's own mail server,
  so the sender learns nothing (unlike remote images). The original
  shows at once; then `Pulse::embedded_images(message)` fetches the raw
  message (as *Save original* does) and the HTML is cleaned again with
  the pictures. A failure leaves the original and offers *Try again*.
  Nothing is stored: the pictures live as long as the pane.
- **The sanitizer writes them in** as `data:` URLs
  (`crates/mime-parser/src/image_urls.rs`), so the frame's CSP and
  sandbox stay as they were and no custom URL scheme is needed. `cid:`
  passes `ammonia`'s scheme list only for that; links with it are removed.
- **Only PNG, JPEG, GIF and WebP**, told by their first bytes
  (`src/embedded.rs`), never by the declared type. No SVG: it is markup.
- **Bounded**: `MAX_EMBEDDED_BYTES` (10 MiB, counted again for every copy
  shown) and `MAX_EMBEDDED_IMAGES` (200). What is left out is counted and
  said in the pane.

Rejected: a custom protocol serving the parts (the frame's unique origin
and the CSP would have to let it in), and storing the pictures with the
message (a migration, and disk space for every signature logo).

## Printing (added 2026-12-31)

*Print…* in a message's menu prints its text; in the original's pane (also
⌘P) it prints the layout that is shown. The sandboxed frame cannot be printed:
printing the page around it would show only the part of the frame that is on
the screen, and printing the frame's own document would take `allow-same-origin` or a script
in it. So the frame stays as it is, and the client prints a document of its
own (`apps/client/src/print.rs`) from a second web view, hidden in the
window:

- scripts are off in that view (`with_javascript_disabled`), it has no IPC
  handler, and it may navigate only to `about:blank`, its own document;
- the document has the frame's policy (`view::original::csp`) and the HTML the
  core cleaned: remote images are in it only if the user loaded them, trackers
  never;
- its data store is in memory: remote pictures are fetched once more, and
  neither they nor cookies reach the disk;
- the lines Pulse writes over the message (subject, people, date, files) are
  opaque and above it, and the sanitizer keeps no style that lays a box over
  others, so that its markup cannot be moved onto them. People
  are named as the message names them, not as the address book does
  (ADR 0037). Blind copies are not printed: paper is given to others.

macOS shows the print sheet and saves the PDF. `wry` does not say when the
sheet closes, and it may print on after that, so the last two documents stay in
memory until others take their place or until Pulse quits. A layout wider than about 1000 pixels is cut off on the
right: WebKit shrinks a page only that far.

This is the second web view that option 4 found missing. The pane keeps the
frame, whose three layers are enough, and which scrolls and resizes with the
window.

## Consequences

- **WebKit caches remote images.** `dioxus-desktop` uses WebKit's
  default data store (0.7.10 does not pass on `wry`'s `with_incognito`),
  so images loaded after *Load remote images* are
  cached in plaintext under `~/Library/Caches/<id>/WebKit` and
  `~/Library/WebKit/<id>` (`<id>` is `dev.letsoft.pulse` in the bundle,
  `pulse` under `cargo run`). Pulse removes those folders at every
  start, before the WebView exists, and when it quits, after it is gone;
  while Pulse runs they stay (ADR 0030). Recorded in the threat model.
- **Embedded pictures are decoded without a click.** A hostile picture
  reaches WebKit's PNG, JPEG, GIF and WebP decoders as soon as the user
  opens the original, where a remote one waits for *Load remote images*.
  That is what every mail client does, and macOS updates the decoders.
- **A `cid:` picture in another format** (SVG, HEIC, TIFF, BMP) is in
  neither the chat's files nor the original, as before; the pane says so
  and points to *Save original*.
- **Mail stored from its structure** (over the sync limit) does not show
  its embedded pictures: they are in the chat as attachments.
- **Layout can differ from the sender's**: stylesheets, `class`-based
  styling and CSS with URLs are removed, so some newsletters look plainer.
  The frame is a light "paper" in both themes.
- **Links leave Pulse on click**: the browser then loads the page, which
  the sender may track; Pulse adds `noopener noreferrer`.
- **Two `html5ever` versions in the lock file**: 0.40.1 (Pulse and
  `ammonia`) and 0.29.1 (`wry`'s Linux/Android HTML path, not built on
  macOS). The xtask lock check guards the pair that matters; updating
  `ammonia` means updating the `html5ever` pin with it and reviewing the
  budget.
- **Opened files are plaintext** while they exist; an app that keeps one
  open keeps reading it after Pulse removes it (threat model).
- Very complex HTML (past the budget) is not shown; the user can save the
  `.eml` instead.
