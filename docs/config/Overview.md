# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys. `F2` in the open overview changes
them while you watch, and saves them back here (see [Settings](../overview.md#settings)).

```yaml
overview:
  layout: "grid"
  grid_columns: 0
  gap: 40
  margin: 64
  dim: 0.45
  selection_dim: 0.28
  show_labels: true
  label_size: 15
  lean: 6
  transition: "zoom"
  easing: "smooth"
  duration_ms: 380
  close_duration_ms: null
  hot_corner:
    corner: "none"
    delay_ms: 300
  look:
    corner_radius: 14
    font_family: "Segoe UI Variable Text"
    colors:
      accent: "accent"
```

Lengths here are plain numbers of logical pixels, e.g. `gap: 24`, not `"24px"`.

## Cards

### Layout

How the workspaces' cards are laid out.

- `grid` (default): rows of flat cards.
- `curve`: the grid on the inside of a curved wall, like a curved monitor, each card bent with
  it.
- `carousel`: a ring turning about the upright axis, each card bent to the ring. The selected
  card turns to the front; the arrow keys and the wheel turn the ring, and a click on a card
  beside the front one turns it to the front (a click on the front one picks it).
- `coverflow`: a row, the selected card flat in the middle and the rest turned toward it, moved
  as the carousel.
- `fan`: a hand of cards fanned out from below the screen, the selected one upright and
  raised, moved as the carousel.
- `stack`: a deck going back into the distance, the selected card in front and those after it
  behind and above it, fainter the further back; those before it are gone past. Moved as the
  carousel.

```yaml
overview:
  layout: "carousel"
```

### Grid columns

Columns of `grid` and `curve`, `1` to `12`. `0` (default) picks however many show the cards
largest. The other layouts ignore it.

### Gap and margin

- `gap`: space between cards, `0` to `200`. Default: `40`.
- `margin`: space kept free along the screen's edges, `0` to `300`. Default: `64`.

### Dim

- `dim`: how dark the wallpaper behind the cards turns, `0` (not at all) to `1` (black).
  Default: `0.45`.
- `selection_dim`: how dark the other cards on its screen turn while one is selected, `0` (not
  at all) to `0.8`. Default: `0.28`.

### Labels

- `show_labels`: whether each card has its workspace's name under it. Default: `true`.
- `label_size`: height of the name, `8` to `40`. Default: `15`.

### Lean

How far the card under the cursor leans toward it, in degrees, `0` (not at all) to `15`.
Default: `6`.

## Motion

### Transition

How the overview comes in over the desktop and goes again.

- `zoom` (default): the desktop shrinks into its card, and the picked card grows back into the
  desktop.
- `fade`: the cards fade in where they rest, growing a little, over the desktop.
- `rise`: the cards rise from below as they fade in, and sink as they go.
- `none`: at once.

### Easing

The curve every motion eases along: the transition, and the turns of the carousel, coverflow,
fan and stack.

- `smooth` (default): a soft start and a long, gentle settle.
- `snappy`: most of the way at once, then settling.
- `gentle`: slow at both ends.
- `linear`: even speed throughout.
- A cubic Bézier's `[x1, y1, x2, y2]`, as in CSS, e.g. `[0.3, 0, 0.2, 1]`. `y`s past `0` or `1`
  overshoot and come back.

```yaml
overview:
  transition: "rise"
  easing: [0.2, 1.3, 0.3, 1]
```

### Duration

- `duration_ms`: length of the opening and of moves within the overview, `0` (instant) to
  `1500`. Default: `380`.
- `close_duration_ms`: length of the closing, `0` to `1500`; unset (default) for
  `duration_ms`.

## Hot corner

A monitor corner that opens the overview when the cursor rests in it, once per visit and not
while a mouse button is held.

- `corner`: `none` (default), `top_left`, `top_right`, `bottom_left` or `bottom_right`.
- `delay_ms`: how long the cursor rests there first. `0` opens it at once. Default: `300`.

```yaml
overview:
  hot_corner:
    corner: "top_left"
    delay_ms: 300
```

## Look

Under `overview.look`.

### Corner radius

Rounding of the cards. `0` for square. Default: `14`.

### Font family

Font of the overview's text: workspace names, the search box and the settings panel. Falls back
to Segoe UI where it isn't installed. Default: `"Segoe UI Variable Text"`.

### Colors

`accent` takes any [color](Colors.md); the rest take hex.

- `accent`: highlights of the settings panel and search. Default: the focused window's border
  color.
- `card`: the settings panel. Default: `"#1c1c20e6"`.
- `surface`: behind a window without a picture yet, and the search box. Default: `"#2a2a30ff"`.
- `text`: Default: `"#f2f2f5ff"`.
- `subtext`: secondary text, e.g. the search's hit count. Default: `"#b4b4bcff"`.

```yaml
overview:
  look:
    colors:
      accent: "accent"
      surface: "#2a2a30ff"
```

## Moving from the old overview

The old overview, with its named layouts, is gone. Its settings are no longer read:
`engine`, `layouts`, `search_hint`, `wallpaper`, `animation`, `effects`,
`look.window_highlight`, and `look.colors.caption` and `look.colors.search`. Delete them, or
the config lists them as unknown keys. The keys that were under `v2:` now go straight under
`overview:`, as above. `toggle-overview --layout <name>` no longer exists: use
`toggle-overview`.
