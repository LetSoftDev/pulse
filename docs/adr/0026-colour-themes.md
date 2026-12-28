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
  accent; its colours are settings next to it (`own_accent`, `own_messages`) and
  stay when another accent is chosen. `AppRoot` gives the shades that
  `view/shades.rs` computes as an inline `style`; everything else is a rule in
  `tokens.css`. The picker shows the result in both modes before it is applied.
- **The user's messages may have another colour or a gradient of two.** Only
  with the own accent. `.bubble.out` alone knows: it gives the `--accent` tokens
  the values of the `--message` ones for everything in it. Each message has the
  whole gradient; one across the window would show most messages in one colour.
- **A bright colour stays, its text turns dark.** A colour is changed only where
  it could not be read or seen: a middle one is darkened a little for white
  text, the brightest (pure yellow, almost white) are darkened in the light, an
  almost black one is lifted in the dark, and so are both ends of a gradient
  that is too dark somewhere for its dark text.
- **The knob of a switch is white**, on a pale accent too: it is no text, and
  its place says whether the switch is on. Only on an almost white accent it is
  dark.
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
measures 4096 own colours and 4096 gradients in every theme; `view/shades.rs`
knows how bright the hardest surfaces are, so a theme with harder ones fails the
test until that is updated. The two blocks for dark must still be kept the same;
a test compares them.
