# pulse-ui

Pulse's desktop UI (spec §8, ADR 0012): the screens, components, design
tokens, i18n and view logic of the Dioxus client. It has no renderer, so
it builds and tests headless on every platform; `pulse-client` puts it in
a window.

- **Layout:** `assets/` (the design tokens in `tokens.css`, the
  component styles in `components.css`), `src/i18n/` (typed strings,
  English and Russian), `src/view/` (plain functions: formatting, the
  conversation timeline, form validation, the composer, event refresh
  rules), `src/components/` (small presentational components),
  `src/screens/` (screens composed of components, props in and events
  out), `src/app/` (the containers: facade calls, resources, the event
  loop).
- **May depend on:** `pulse-core` (the `Pulse` facade, its view DTOs, the
  `Clock` port), Dioxus without a renderer (`dioxus` with `macro`,
  `html`, `signals`, `hooks`), `jiff` (the local time zone), `tokio`
  (timers), `futures-util`.
- **Must not:** import `pulse-runtime`, a renderer (`dioxus-desktop`),
  or protocol, SQL or crypto crates; read the system clock (it gets a
  `Clock`); write files (the client passes a `Platform`); use a color
  outside `assets/tokens.css`; show a string that is not in the i18n
  tables.
- **Looking at the screens:** `cargo xtask preview` writes every screen
  (both themes, English and Russian) as static HTML to `target/preview/`;
  open `target/preview/index.html` in a browser. The sample data is in
  `src/preview/fixtures.rs`, the list of screens in
  `src/preview/gallery.rs`.
- **Tests:** `cargo test -p pulse-ui`. View logic has unit tests;
  components and screens are rendered to HTML with `dioxus-ssr`; the
  containers run in a headless `VirtualDom` over `pulse_core::testing::
  FakeCore`. No display, network or Docker is needed.
