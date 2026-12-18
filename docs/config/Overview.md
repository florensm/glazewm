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
    columns: 0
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
  states:
    selected: {}
    hit: {}
    miss: {}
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
  open:
    from: {}
    stagger_ms: 0
    order: "from_selected"
  close:
    to: {}
    stagger_ms: 0
    order: "to_selected"
  search:
    position: "top"
    text_size: null
    corner_radius: null
    match: ["title", "app", "workspace"]
    fuzzy: false
    misses: "dim"
    miss_opacity: 0.35
    empty_card_dim: 0
    gather: false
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
- `columns`: cards per row, which `up` and `down` move by. `0` (default) is one row, moved
  through with `left` and `right`; `1` is a column, moved through with `up` and `down` too, for
  layouts going down the screen; `4` suits a grid of 4 columns.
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

A hand of cards fanned out about a point two screens below (`swing_center`'s default), the
selected one upright and raised. The front place lifts it; the first step drops back to `y: 0`
and the next adds `4` degrees each, so only the swing repeats. `shown: 4` hides cards that would
leave a 16:9 screen's sides.

```yaml
overview:
  layout: "custom"
  custom_layout:
    card_size: [0.34, 0.4]
    shown: 4
    front: { y: -0.04 }
    after:
      - { y: 0, swing: 4 }
      - { swing: 8 }
```

`custom_layout` isn't in the `F2` panel; edit it here and the overview picks it up as the config
reloads.

### States

How cards move from where the layout puts them, in every layout, under `overview.states`:

- `selected`: the selected card (under the cursor, or picked with the keys).
- `hit`: while searching, cards holding a window the search matches.
- `miss`: while searching, cards holding none.

Each takes the keys of a [custom layout's place](#custom-layout), but as a change: `x`, `y`, `z`
and the turns (`roll`, `tilt`, `turn`, `orbit`, `bend`) add to the card's own, and `scale` and
`opacity` multiply it. `swing` isn't used. A selected card is also a hit or a miss while
searching, and gets both. Cards move to their states as the selection or search changes, along
`duration_ms` and `easing`, and the selected card is drawn over the rest while a state moves it.

A card hides what it covers from the cursor, so a selected card that grows over its neighbours
keeps them from being pointed at; raising it clear of them (a negative `y`) keeps them in reach.

```yaml
overview:
  layout: "grid"
  states:
    # Lifts toward you, tipping back.
    selected: { z: 0.03, scale: 1.08, tilt: -8 }
    # Cards without a hit shrink and fade while searching.
    miss: { scale: 0.8, opacity: 0.35 }
```

A bookshelf: workspaces as spines, a selected one lifted out and turned to you, and search hits
half pulled from the shelf.

```yaml
overview:
  layout: "custom"
  custom_layout:
    follow_selection: false
    hide_backs: false
    card_size: [0.36, 0.56]
    shown: 12
    front: { x: -0.4, turn: 84 }
    after:
      - { x: -0.3, turn: 80 }
  states:
    selected: { turn: -64, y: -0.3, z: 0.04, scale: 0.85 }
    hit: { turn: -30, z: 0.05, y: -0.02 }
    miss: { y: 0.03, opacity: 0.4 }
```

`states` isn't in the `F2` panel; edit it here and the overview picks it up as the config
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
  layout: "coverflow"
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

### Open and close

Where cards come in from as the overview opens, and go to as it closes, one after another if
you like, under `overview.open` and `overview.close`:

- `open.from`: where cards start, as a change from where they rest, in place of the
  transition's start. Takes the keys of a [state](#states): `x`, `y`, `z` and the turns add,
  `scale` and `opacity` multiply. Set `opacity: 0` to have them fade in. Unset (default) keeps
  the transition's start.
- `close.to`: where cards end, the same way. Set `opacity: 0` to have them fade out.
- `stagger_ms`: between one card's start and the next's, `0` to `200`; the starts spread over a
  second at most, so many cards still come in quickly. Default: `0`, all at once.
- `order`: the order cards start in, by where they are on screen: `from_selected` (default for
  `open`: nearest the selected card first), `to_selected` (default for `close`: furthest
  first), `left_to_right`, `right_to_left`, `top_to_bottom`, `bottom_to_top` or `random` (the
  same shuffle each time). Cards in line start together, e.g. a grid's column going
  `left_to_right`.

With `transition: zoom`, the workspace zoomed out of and back into still zooms, at once; the
rest follow `open` and `close`. The overview hides once the last card has gone. `transition:
none` opens and closes at once, without either.

```yaml
overview:
  transition: "zoom"
  duration_ms: 500
  easing: [0.2, 1.3, 0.3, 1]
  open:
    # Cards fly up from below, spinning in.
    from: { y: 0.6, roll: 30, opacity: 0 }
    stagger_ms: 40
  close:
    # The rest fall back into the distance, outer ones first.
    to: { z: -0.5, opacity: 0 }
    stagger_ms: 20
```

`open.from` and `close.to` aren't in the `F2` panel; `stagger_ms` and `order` are.

### Easing

The curve every motion eases along: the transition, and the turns of the carousel, coverflow,
stack and custom layouts.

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

## Search

How the search looks and what it matches, under `overview.search`. See
[Search](../overview.md#search) for how it works.

- `position`: where the box sits: `top` (default) in the margin above the cards, `middle` over
  them, or `bottom` in the margin below them.
- `text_size`: height of the box's text, `8` to `48`. Unset (default) takes
  [`label_size`](#labels).
- `corner_radius`: rounding of the box. Unset (default) rounds its ends fully.
- `match`: what typing looks through, any of `title` (windows' titles), `app` (their process
  names) and `workspace` (workspaces' names, matched when no window is). Default: all three.
- `fuzzy`: whether a word also matches its letters in order with others between, e.g. `vsc` in
  "Visual Studio Code". Plain matches still rank first. Default: `false`.
- `misses`: how the windows a search misses look: `dim` (default) greys and fades them, `hide`
  takes them off their cards (a click there no longer picks them), `none` leaves them as they
  are.
- `miss_opacity`: how opaque a dimmed miss stays, `0` to `1`. Default: `0.35`.
- `empty_card_dim`: how dark a card with no matching window turns, `0` to `0.9`. Default: `0`.
- `gather`: whether the cards with hits gather in the middle, laid out as if they were the only
  ones, while the rest go out of sight. The arrow keys then step through the hits alone.
  Default: `false`.

To move, shrink or turn cards by whether they hold a hit, see [States](#states). States apply
to gathered cards too, from where they gather.

A bookshelf whose search pulls the hits together, half out of the shelf:

```yaml
overview:
  layout: "custom"
  custom_layout:
    follow_selection: false
    hide_backs: false
    card_size: [0.36, 0.56]
    shown: 12
    front: { x: -0.4, turn: 84 }
    after:
      - { x: -0.3, turn: 80 }
  states:
    selected: { turn: -64, y: -0.26, z: 0.04, scale: 0.85 }
    hit: { turn: -30, z: 0.05 }
  search:
    gather: true
    misses: "none"
```

```yaml
overview:
  search:
    position: "middle"
    text_size: 22
    fuzzy: true
    misses: "hide"
    empty_card_dim: 0.5
```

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
