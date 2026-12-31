# pulse-ui

Pulse's desktop UI (spec §8, ADR 0012): the screens, components, design
tokens, i18n and view logic of the Dioxus client. It has no renderer, so
it builds and tests headless on every platform; `pulse-client` puts it in
a window.

- **Layout:** `assets/` (the design tokens in `tokens.css`, the
  styles of shared components in `components.css`, one more file for each
  screen that needs its own, and for the emoji on messages, the Inter font in `fonts/`, the
  emoji to choose from in `emoji/`), `src/i18n/`
  (typed strings, English and Russian), `src/view/` (plain functions: formatting, the
  conversation timeline, form validation, the composer, event refresh
  rules), `src/components/` (small presentational components),
  `src/screens/` (screens composed of components, props in and events
  out), `src/app/` (the containers: facade calls, resources, the event
  loop).
- **May depend on:** `pulse-core` (the `Pulse` facade, its view DTOs, the
  `Clock` port, the export limits `MAX_EXPORT_FILE_BYTES` and
  `MIN_PASSPHRASE_CHARS`, and `ExportFileError::of` to word export file
  errors in the user's language), Dioxus without a renderer (`dioxus`
  with `macro`, `html`, `signals`, `hooks`), `jiff` (the local time
  zone), `tokio` (timers), `futures-util`, `base64` (the font's `data:`
  URL).
- **Must not:** import `pulse-runtime`, a renderer (`dioxus-desktop`),
  or protocol, SQL or crypto crates; read the system clock (it gets a
  `Clock`); write files (the client passes a `Platform`) or read any but
  those the user picks in a file input or drops on a conversation (Dioxus
  `FileData`, its size checked before it is read); use a color outside `assets/tokens.css`;
  show a string that is not in the i18n tables.
- **Fonts:** Inter 4.1 by The Inter Project Authors, from the
  `github.com/rsms/inter` release v4.1 (`assets/fonts/InterVariable.woff2`,
  the roman variable font), under the SIL Open Font License 1.1
  (`assets/fonts/OFL.txt`). `style::stylesheet()` embeds it as a `data:`
  URL, because the WebView has no asset server. The OFL allows bundling
  the font with software; it must not be sold on its own. `cargo deny`
  checks crate licences only, so this note is the font's record.
- **Emoji:** `assets/emoji/emoji.tsv` lists the emoji to choose from, with
  short codes and names; the system's own font draws them. To add or rename
  one, edit its line; the head of the file explains the columns. Emoji newer
  than Unicode 14 are left out, since macOS 12 cannot draw them. Made from
  gemoji 4.1.0 (MIT, `assets/emoji/LICENSE-gemoji.txt`) and the Russian
  annotations of Unicode CLDR 46 (Unicode License,
  `assets/emoji/LICENSE-unicode.txt`).
- **Looking at the screens:** `cargo xtask preview` writes every screen
  (light and dark, English and Russian, some in other colours) as static HTML to `target/preview/`;
  open `target/preview/index.html` in a browser. The sample data is in
  `src/preview/fixtures.rs`, the list of screens in
  `src/preview/gallery.rs` (the conversation screens in
  `src/preview/conversations.rs`).
- **Tests:** `cargo test -p pulse-ui`. View logic has unit tests;
  components and screens are rendered to HTML with `dioxus-ssr`; the
  containers run in a headless `VirtualDom` over `pulse_core::testing::
  FakeCore`. No display, network or Docker is needed.
