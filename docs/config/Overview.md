# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys. `F2` in the open overview changes
them while you watch, and saves them back here (see [Settings](../overview.md#settings)).

```yaml
overview:
  layout: "grid"
  custom_layout:
    follow_selection: true
    card_size: [0.5, 0.55]
    shown: 6
    repeat: 1
    swing_center: [0, 2]
    orbit_radius: 0.42
    hide_backs: true
    front: {}
    after:
      - { x: 0.27, z: -0.22, turn: -50 }
      - { x: 0.35 }
    before: null
  grid_columns: 0
  card_scale: 1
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
- `custom`: each card where [`custom_layout`](#custom-layout) puts it.

### Custom layout

Where the `custom` layout puts each card, under `overview.custom_layout`. You place the front
card, then each card after it, and each place keeps whatever it doesn't set from the one before
it. Past the list, the last step repeats: two places 0.1 apart put the next card 0.1 further.
The cards before the front one mirror those after it, about the screen's upright middle,
unless `before` is set.

- `follow_selection`: whether the selected card is the front one, the rest moving along as the
  selection changes (as in `coverflow`). `false` makes the first card the front one, and no
  card moves. Default: `true`.
- `card_size`: the largest a card is at `scale: 1`, as parts of the screen's `[width, height]`,
  each `0.05` to `1`, times [`card_scale`](#card-scale). Default: `[0.5, 0.55]`.
- `shown`: cards further than this from the front one are hidden, `0` to `64`. Default: `6`.
- `repeat`: how many of the last steps repeat past the list, as a pattern. `2` with places going
  up then down makes a zigzag. Default: `1`.
- `swing_center`: the point `swing` turns cards about, right of and below the screen's middle, as
  parts of the screen's `[width, height]`. Default: `[0, 2]`, two screens below.
- `orbit_radius`: the radius of the ring `orbit` turns cards round, as a part of the screen's
  width, `0.05` to `2`. Default: `0.42`.
- `hide_backs`: whether cards turned away from you fade out instead of showing their backs.
  Default: `true`.
- `front`: the front card's place.
- `after`: the places of the cards after the front one, nearest first.
- `before`: the places of the cards before it, nearest first. Unset (default) mirrors `after`.

A place takes any of:

| Key | Default | Meaning |
| --- | --- | --- |
| `x` | `0` | Right of the screen's middle, as a part of the screen's width. |
| `y` | `0` | Below the middle, as a part of the screen's height. |
| `z` | `0` | Toward you, as a part of the screen's width; negative goes back. |
| `scale` | `1` | Times `card_size`, `0` to `4`. |
| `roll` | `0` | Degrees clockwise, flat on the screen. |
| `tilt` | `0` | Degrees about the horizontal, the top going away. |
| `turn` | `0` | Degrees about the upright, the right side coming toward you. |
| `swing` | `0` | Degrees clockwise about `swing_center`, the card rolling with it: arcs, fans and spirals. |
| `orbit` | `0` | Degrees round a ring of `orbit_radius`, about an upright axis behind the screen. |
| `bend` | `0` | The arc the card is bent into, in degrees: positive brings its sides toward you. |
| `opacity` | `1` | `0` (unseen) to `1`. |

Cards nearer you are drawn over those further back, and clicks go to the card on top.

To bend cards round a ring as `carousel` does, set `bend` to minus the card's width over
`orbit_radius`, in degrees: `-(card width / orbit_radius) × 57.3`, both as parts of the screen's
width. Neighbours stop overlapping once `orbit` steps by about that angle as well.

#### Styles

Each is a whole `custom_layout`; put it under `overview:` with `layout: "custom"`.

A hand of cards, swung about a point below the screen:

```yaml
custom_layout:
  card_size: [0.42, 0.5]
  swing_center: [0, 1.6]
  shown: 3
  front: { y: -0.05 }
  after:
    - { swing: 8, y: 0, z: -0.01 }
    - { swing: 16, z: -0.02 }
```

A helix: a ring that climbs as it turns.

```yaml
custom_layout:
  card_size: [0.18, 0.24]
  orbit_radius: 0.4
  shown: 8
  front: { y: 0.2, tilt: 6, bend: -26 }
  after:
    - { orbit: 30, y: 0.13 }
  before:
    - { orbit: -30, y: 0.27 }
```

A tipped ring, each card bent to it:

```yaml
custom_layout:
  card_size: [0.36, 0.42]
  shown: 3
  front: { tilt: 10, bend: -49 }
  after:
    - { orbit: 55 }
```

A spiral winding in round the screen's middle, only after the front card:

```yaml
custom_layout:
  card_size: [0.3, 0.32]
  swing_center: [0, 0]
  shown: 8
  front: { y: -0.3 }
  after:
    - { swing: 50, y: -0.26, scale: 0.86, z: -0.02 }
  before:
    - { swing: -50, opacity: 0 }
```

A wave: a row going up and down, `repeat: 2` making the pattern.

```yaml
custom_layout:
  card_size: [0.24, 0.3]
  repeat: 2
  shown: 3
  after:
    - { x: 0.2, y: -0.09, roll: -5, turn: -15 }
    - { x: 0.4, y: 0, roll: 0, turn: -15 }
```

A deck, as `stack`, the cards gone past flying toward you:

```yaml
custom_layout:
  front: { y: -0.05 }
  after:
    - { x: 0.03, y: -0.09, z: -0.16, opacity: 0.88 }
  before:
    - { z: 0.16, opacity: 0 }
```

A tumbling deck: the cards behind lean left and right in turn, and those gone past fall away.

```yaml
custom_layout:
  card_size: [0.45, 0.5]
  repeat: 2
  front: { y: -0.03 }
  after:
    - { x: 0.025, y: -0.07, z: -0.14, roll: 4, opacity: 0.85 }
    - { x: 0.05, y: -0.14, z: -0.28, roll: -3, opacity: 0.7 }
  before:
    - { y: 0.4, roll: -20, opacity: 0 }
```

Windows' cascade, fixed in place:

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.5, 0.5]
  front: { x: -0.18, y: -0.2 }
  after:
    - { x: -0.13, y: -0.13, z: -0.03 }
```

A staircase going down to the right, fixed in place:

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.3, 0.3]
  front: { x: -0.3, y: -0.3, tilt: 25 }
  after:
    - { x: -0.15, y: -0.15, z: -0.05 }
```

`custom_layout` isn't in the `F2` panel; edit it here and the overview picks it up as the config
reloads.

### Grid columns

Columns of `grid` and `curve`, `1` to `12`. `0` (default) picks however many show the cards
largest. The other layouts ignore it.

### Card scale

How large the cards are, times the layout's own size, `0.5` to `2`. Cards never grow past the
size of their workspace. `grid` and `curve` ignore it, as their cards fill the screen. With
`custom`, it multiplies `custom_layout.card_size`. Default: `1`.

```yaml
overview:
  layout: "fan"
  card_scale: 1.3
```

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
