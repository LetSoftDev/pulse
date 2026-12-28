# 0026. Themes and accents colour the whole app

Status: accepted, 2026-12-26; changed 2026-12-28 (a theme coloured only the
conversation before, and the logo was always blue; then the own accent came).

## Context

The design offers three light themes, three dark ones and eight accents (four
more came later). They must not become a stylesheet for each combination, and
each must be readable (4.5:1, ENGINEERING §8). On the boards the list and Settings stay neutral with any
theme. The owner of the project prefers a window of one colour.

## Decision

- **Three settings next to `theme`** (`light_theme`, `dark_theme`, `accent`),
  stored as rows of `settings`: no migration. An export file without them opens
  with the defaults.
- **CSS chooses.** `AppRoot` puts the settings on the root element as
  attributes. In `tokens.css` an accent sets `--pick-*`, a theme `--light-*` or
  `--dark-*`, and the light or the dark ones become the tokens components use.
  Rust never asks whether the system is dark, and a change of it shows at once.
- **A theme sets the background, the surfaces, lines and muted text** of the
  whole window. Components do not know about themes.
- **What floats keeps its shadow in every theme** (`--shadow-raised`). Only the
  bubbles are flat in Mono and Ink: a menu without a shadow would melt into the
  list under it.
- **Mono and Ink have their own accent**, black and white.
- **An accent has two colours**: `--accent` fills, `--accent-text` writes and
  draws rings. Amber cannot be read on white, nor Plum on black. The boards write
  with the fill colour; the rule wins.
- **The user can make an accent of any colour.** `Accent::Own` is one more
  accent; its colour is a setting next to it (`own_accent`) and stays when
  another accent is chosen. `view/shades.rs` computes from it what the rules of
  the other accents say: the fill and the text, for light and for dark, each the
  nearest shade that can be read, and dark text on a pale colour. `AppRoot`
  gives them as an inline `style`; everything else is a rule in `tokens.css`.
  The picker shows the result in both modes before it is applied.
- **The logo in the app takes the accent**, so in Mono and Ink it has one colour
  and the green dot. The icon in the Dock stays blue.
- **Light or dark follows macOS** or the user's choice. There is no timetable of
  Pulse's own: macOS has one.
- **`tests/theme_contrast.rs` measures every combination**, so a new theme or
  accent cannot be hard to read.

## Alternatives considered

- **The theme colours only the conversation**, as on the boards: this was the
  first version. The window then had two backgrounds.
- **`light-dark()` and `color-mix()`**: shorter, but not in the WebKit of the
  oldest macOS Pulse runs on.
- **The own colour exactly as picked**: half of all colours cannot be read on
  white or on black.
- **`<input type="color">`**: it opens the colour panel of macOS, which shows
  neither the messages nor the shades.

## Consequences

A new accent is one rule in `tokens.css`, a variant of `Accent`, its place in
`ACCENTS` and a name in two languages; the test takes it from there. It also
measures 4096 own colours in every theme; `view/shades.rs` knows how bright the
hardest surfaces are, so a theme with harder ones fails the test until that is
updated. The two blocks for dark must still be kept the same; a test compares
them.
