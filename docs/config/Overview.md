# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys. `F2` in the open overview changes
them while you watch, and saves them back here (see [Settings](../overview.md#settings)).

```yaml
overview:
  area: "monitor"
  dock: null
  layout:
    follow_selection: false
    center: true
    card_size: [0.25, 0.25]
    shown: 64
    columns: 3
    repeat: 3
    swing_center: [0, 2]
    orbit_radius: 0.42
    hide_backs: true
    wobble: {}
    wobble_seed: 0
    front: {}
    after:
      - { x: 0.27 }
      - { x: 0.54 }
      - { x: 0, y: 0.29 }
    before: null
  layout_rules: []
  card_scale: 1
  states:
    workspaces: {}
    displayed: {}
    empty: {}
    hit: {}
    miss: {}
    hovered: {}
    selected: {}
  margin: 64
  dim: 0.45
  selection_dim: 0.28
  show_labels: true
  label_size: 15
  label_position: "below"
  lean: 6
  windows:
    previews: true
    minimized: "search"
    gap: 0
    corner_radius: null
    icons: false
    titles: false
    badge_size: 28
    badge_position: "bottom"
    expose:
      style: "off"
      cards: "all"
      gap: 32
      max_size: 0.92
      small_window_boost: 0
      stack_tabs: true
      lift: 0.03
      arrow_keys: "windows"
      motion: "smooth"
      search: "gather"
      miss_scale: 0.8
  transition: "zoom"
  easing: "smooth"
  duration_ms: 380
  open:
    from: {}
    stagger_ms: 0
    order: "from_selected"
    duration_ms: null
    easing: null
  close:
    to: {}
    stagger_ms: 0
    order: "to_selected"
    duration_ms: null
    easing: null
  moves:
    duration_ms: null
    easing: null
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
    hit_outline: 2
    hit_color: null
    no_match_color: "#f38ba8ff"
    shake: true
  hot_corner:
    corner: "none"
    delay_ms: 300
  look:
    corner_radius: 14
    font_family: "Segoe UI Variable Text"
    colors:
      accent: "accent"
      label: null
    outline:
      width: 0
      color: null
    shadow:
      opacity: 0
      blur: 24
      offset: [0, 8]
      color: "#000000ff"
    backdrop:
      blur: 0
      color: null
    panel:
      color: null
      padding: 24
      corner_radius: 20
      header: false
      header_size: 16
  preset: null
  presets: {}
```

Lengths here are plain numbers of logical pixels, e.g. `margin: 24`, not `"24px"`.

## Presets

Overviews to switch between, by name, under `overview.presets`: each is the overview's own
settings with the ones it sets changed, so a preset only lists what differs. Mappings merge key
by key (`look: { font_family: "Arial" }` keeps the other `look` settings); anything else
replaces what it had, lists whole.

- `presets`: names, each with the settings it changes. A preset sets no `preset` or `presets`
  of its own.
- `preset`: the one the overview opens with; unset (default) for the overview's own settings.
  It must name a preset.

`toggle-overview --preset <name>` opens that preset instead; run while the overview shows
another, it switches to it. In the `F2` panel, `preset` switches between them, and every
change, and save, then goes to the preset shown, under `overview.presets.<name>`. Save or put
back changes before switching. `hot_corner` is always the overview's own.

```yaml
overview:
  preset: "grid"
  presets:
    grid: {}
    shelf:
      layout:
        center: true
        card_size: [0.3, 0.3]
        front: { turn: 84 }
        after: [{ x: 0.1, turn: 80 }]
      windows: { gap: 4, corner_radius: 8 }
    fast:
      duration_ms: 160
      easing: "snappy"
      transition: "fade"
```

```yaml
keybindings:
  - commands: ["toggle-overview"]
    bindings: ["alt+w"]
  - commands: ["toggle-overview --preset shelf"]
    bindings: ["alt+shift+w"]
```

## Area and dock

- `area`: what the overview covers of each monitor. `"monitor"` (default) covers all of it,
  app bars and the taskbar included; `"work_area"` only the working area the windows tile in,
  leaving app bars (e.g. YASB), the taskbar and a dock on show. It zooms out of and back into
  the windows there as ever. In the `F2` panel.
- `dock`: docks the overview along an edge of each monitor's working area instead, as a strip
  the windows tile beside. Unset (default) for an overview that covers the desktop.
  - `edge`: `"left"`, `"right"` (default), `"top"` or `"bottom"`.
  - `size`: how far it reaches in from that edge, in logical pixels: from 80 to half the
    working area (default 280).

Set `dock` in a preset, and `toggle-overview --preset <name>` docks that overview, and undocks it
when run again; the windows move aside as it comes and back as it goes. Docked, it stays open as
you work: it never takes the keyboard (so has no search or `F2` panel), and keybindings run on
the WM as ever. Clicking a card switches to its workspace, clicking a window focuses it, and
dragging a window onto a card moves it there; its selection is always the WM's focus. Clicking
off the cards does nothing. It runs apart from the overview that covers the desktop, which
`toggle-overview` still opens over it.

It stays under topmost windows and goes over the others, which can't tile under it; a
fullscreen window covers it. Its cards show the workspaces as their windows tile beside it. Its
layout lays cards out in the strip, so `card_size`, `x` and `y` are parts of the strip's
width and height. A column suits a side dock, a row a top or bottom one; with
`follow_selection`, it scrolls to keep the focused workspace's card in the middle. `transition: "zoom"`
zooms the displayed card from where it rests, as the others; `"fade"` or `"rise"` suit a dock
better. `F2` shows no dock preset.

```yaml
overview:
  presets:
    side:
      dock: { edge: "right", size: 260 }
      transition: "fade"
      duration_ms: 200
      margin: 16
      dim: 0.6
      lean: 0
      selection_dim: 0
      show_labels: true
      label_size: 12
      layout:
        follow_selection: true
        center: false
        card_size: [0.9, 0.15]
        shown: 64
        columns: 1
        repeat: 1
        front: {}
        after: [{ y: 0.17 }]
        before: [{ y: -0.17 }]
      layout_rules: []
      states: { selected: { scale: 1.04 }, hovered: { scale: 1.02 } }
```

```yaml
keybindings:
  - commands: ["toggle-overview --preset side"]
    bindings: ["alt+shift+d"]
```

## Cards

### Layout

Where each workspace's card goes, under `overview.layout`. You place the front card, then each
card after it, and each place keeps whatever it doesn't set from the one before it. Past the
list, the last step repeats: two places 0.1 apart put the next card 0.1 further. The cards
before the front one mirror those after it, about the screen's upright middle, unless `before`
is set. [Examples](#layout-examples) builds grids, rings, rows, decks and fans this way.

Left out, `layout` is the [grid](#grid) below. A `layout` you write starts from these instead,
for each key it leaves out:

- `follow_selection`: whether the selected card is the front one, the rest moving along as the
  selection changes. The arrow keys and the wheel then move every card, and a click on a card
  beside the front one brings it to the front (a click on the front one picks it). `false` makes
  the first card the front one, and no card moves. Default: `true`.
- `center`: whether the cards shown move together so their middles span the middle of the
  screen, however many there are: a grid of two rows sits as high as one of three. Suits layouts
  that don't follow the selection. Default: `false`.
- `card_size`: the largest a card is at `scale: 1`, as parts of the screen's `[width, height]`,
  each `0.05` to `1`, times [`card_scale`](#card-scale). Default: `[0.5, 0.55]`.
- `shown`: cards further than this from the front one are hidden, `0` to `64`. Default: `6`.
- `columns`: cards per row, which `up` and `down` move by. `0` (default) is one row, moved
  through with `left` and `right`; `1` is a column, moved through with `up` and `down` too, for
  layouts going down the screen; `3` suits a grid of 3 columns.
- `repeat`: how many of the last steps repeat past the list, as a pattern. `2` with places going
  up then down makes a zigzag; `3` with two steps along a row and one back to the start of the
  next makes rows of 3. Default: `1`.
- `swing_center`: the point `swing` turns cards about, right of and below the screen's middle, as
  parts of the screen's `[width, height]`. Default: `[0, 2]`, two screens below.
- `orbit_radius`: the radius of the ring `orbit` turns cards round, as a part of the screen's
  width, `0.05` to `2`. Default: `0.42`.
- `hide_backs`: whether cards turned away from you fade out instead of showing their backs.
  Default: `true`.
- `wobble`: how far each card strays from its place at most, as a place's keys: `{ roll: 4 }`
  turns each card up to 4 degrees either way. Each card's amounts are picked at random but the
  same every time, and a card keeps its own as it moves. Default: `{}`, none.
- `wobble_seed`: another number picks other amounts. Default: `0`.
- `front`: the front card's place. Default: `{}`, in the middle.
- `after`: the places of the cards after the front one, nearest first. Default: a row going
  back, `[{ x: 0.27, z: -0.22, turn: -50 }, { x: 0.35 }]`.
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

To bend cards round a ring, set `bend` to minus the card's width over `orbit_radius`, in
degrees: `-(card width / orbit_radius) × 57.3`, both as parts of the screen's width. Neighbours
stop overlapping once `orbit` steps by about that angle as well.

#### Layout examples

Each is a whole `layout`; copy one in and change what you like. Steps are worked out for a 16:9
screen.

##### Grid

Rows of three flat cards in reading order, in the middle of the screen. The layout you get
without one. Two steps go along the row and the third goes back to the start of the next, and
`repeat: 3` repeats all three. For four columns, add a step and set `columns` and `repeat` to
`4`.

```yaml
overview:
  layout:
    follow_selection: false
    center: true
    card_size: [0.25, 0.25]
    shown: 64
    columns: 3
    repeat: 3
    after:
      - { x: 0.27 }
      - { x: 0.54 }
      - { x: 0, y: 0.29 }
```

##### Curve

The grid on the inside of a curved wall, like a curved monitor: the side columns come toward
you, turn to face the middle and bend with the wall.

```yaml
overview:
  layout:
    follow_selection: false
    center: true
    card_size: [0.25, 0.25]
    shown: 64
    columns: 3
    repeat: 3
    front: { x: -0.265, z: 0.045, turn: 19.3, scale: 0.92, bend: 16.5 }
    after:
      - { x: 0, z: 0, turn: 0 }
      - { x: 0.265, z: 0.045, turn: -19.3 }
      - { x: -0.265, y: 0.267, turn: 19.3 }
```

##### Carousel

A ring turning about the upright axis, the selected card in front, each card bent to the ring.
Cards turning past its sides fade.

```yaml
overview:
  layout:
    card_size: [0.36, 0.42]
    front: { bend: -49 }
    after:
      - { orbit: 55 }
```

##### Coverflow

A row, the selected card flat in the middle and the rest behind it, turned toward it.

```yaml
overview:
  layout:
    card_size: [0.5, 0.55]
    after:
      - { x: 0.27, z: -0.22, turn: -55 }
      - { x: 0.345 }
```

##### Stack

A deck going back into the distance: the selected card in front, those after it behind, above
and fainter, those before it gone past you.

```yaml
overview:
  layout:
    card_size: [0.5, 0.55]
    after:
      - { x: 0.03, y: -0.045, z: -0.16, opacity: 0.88 }
    before:
      - { z: 0.16, opacity: 0 }
      - { z: 0.32 }
      - { z: 0.48 }
      - { z: 0.48 }
```

##### Desk

The grid, scattered like photos on a desk: each card turned and pushed a little off its place.

```yaml
overview:
  layout:
    follow_selection: false
    center: true
    card_size: [0.25, 0.25]
    shown: 64
    columns: 3
    repeat: 3
    wobble: { x: 0.012, y: 0.015, roll: 5 }
    wobble_seed: 3
    after:
      - { x: 0.27 }
      - { x: 0.54 }
      - { x: 0, y: 0.29 }
```

##### Fan

A hand of cards fanned out about a point two screens below (`swing_center`'s default), the
selected one upright and raised. The front place lifts it; the first step drops back to `y: 0`
and the next adds `4` degrees each, so only the swing repeats. `shown: 4` hides cards that would
leave the screen's sides.

```yaml
overview:
  layout:
    card_size: [0.34, 0.4]
    shown: 4
    front: { y: -0.04 }
    after:
      - { y: 0, swing: 4 }
      - { swing: 8 }
```

`layout` isn't in the `F2` panel; edit it here and the overview picks it up as the config
reloads.

### Layout rules

Other layouts for some monitors, or for how many workspaces a monitor has, under
`overview.layout_rules`. Each monitor takes the first rule that applies to it, and `layout`
when none does.

- `monitor`: the monitor it applies to, numbered from `0` left to right, as in
  [`bind_to_monitor`](Workspaces.md#bind-to-monitor). Unset (default): any.
- `min_workspaces`, `max_workspaces`: the fewest and most workspaces the monitor may have, not
  counting the **+** card and the special workspace. Unset (default): any.
- `layout`: a whole [layout](#layout), whose keys left out take the same defaults.

A column of cards on the second monitor, and a row turned toward the middle on others with four
workspaces or fewer:

```yaml
overview:
  layout_rules:
    - monitor: 1
      layout:
        follow_selection: false
        center: true
        card_size: [0.4, 0.2]
        shown: 64
        columns: 1
        after:
          - { y: 0.24 }
    - max_workspaces: 4
      layout:
        follow_selection: false
        center: true
        card_size: [0.3, 0.4]
        after:
          - { x: 0.33, turn: -12 }
```

`layout_rules` isn't in the `F2` panel.

### States

How cards move from where the layout puts them, in every layout, under `overview.states`:

- `workspaces`: cards of workspaces by name, e.g. `{ "9": { y: 0.05, opacity: 0.6 } }` to set
  one apart.
- `displayed`: the card of the workspace its monitor shows.
- `empty`: cards of workspaces without windows, the **+** card's included.
- `hit`: while searching, cards holding a window the search matches.
- `miss`: while searching, cards holding none.
- `hovered`: the card under the cursor.
- `selected`: the selected card, picked with the keys or under the cursor.

Each takes the keys of a [layout's place](#layout), but as a change: `x`, `y`, `z`
and the turns (`roll`, `tilt`, `turn`, `orbit`, `bend`) add to the card's own, and `scale` and
`opacity` multiply it. `swing` isn't used. A card in several states takes each, in the order
above, so a card under the cursor is both `hovered` and `selected`, while one the keys moved to
is only `selected`. Cards move to their states as they change, along [`moves`' timing](#duration),
and the selected card is drawn over the rest while a state moves it.

A card hides what it covers from the cursor, so a hovered or selected card that grows over its
neighbours keeps them from being pointed at; raising it clear of them (a negative `y`) keeps them
in reach. A card the cursor moved by `hovered` or `selected` still holds the cursor where it was
before, so it doesn't move away and back.

```yaml
overview:
  states:
    # Lifts toward you, tipping back.
    selected: { z: 0.03, scale: 1.08, tilt: -8 }
    # Cards without a hit shrink and fade while searching.
    miss: { scale: 0.8, opacity: 0.35 }
    # Where you are now stands a little forward; empty workspaces fade.
    displayed: { z: 0.02 }
    empty: { opacity: 0.6 }
    # Workspace "9" sits a little lower and fainter than the rest.
    workspaces:
      "9": { y: 0.04, opacity: 0.7 }
```

A bookshelf: workspaces as spines, a selected one lifted out and turned to you, and search hits
half pulled from the shelf. `center` keeps the shelf in the middle however many workspaces it
holds.

```yaml
overview:
  layout:
    follow_selection: false
    center: true
    hide_backs: false
    card_size: [0.36, 0.56]
    shown: 12
    front: { turn: 84 }
    after:
      - { x: 0.1, turn: 80 }
  states:
    selected: { turn: -64, y: -0.3, z: 0.04, scale: 0.85 }
    hit: { turn: -30, z: 0.05, y: -0.02 }
    miss: { y: 0.03, opacity: 0.4 }
```

`states` isn't in the `F2` panel; edit it here and the overview picks it up as the config
reloads.

### Card scale

How large the cards are, times the layout's `card_size`, `0.5` to `2`. Cards never grow past the
size of their workspace. Default: `1`.

```yaml
overview:
  card_scale: 1.3
```

### Margin

Space kept free along the screen's edges, `0` to `300`. Default: `64`.

### Dim

- `dim`: how dark the wallpaper behind the cards turns, `0` (not at all) to `1` (black).
  Default: `0.45`.
- `selection_dim`: how dark the other cards on its screen turn while one is selected, `0` (not
  at all) to `0.8`. Default: `0.28`.

### Labels

- `show_labels`: whether each card has its workspace's name. Default: `true`.
- `label_size`: height of the name, `8` to `40`. Default: `15`.
- `label_position`: where the name goes: `below` (default) or `above` the card, taking room
  beside it, or on it, `inside_top` or `inside_bottom`.

Names are drawn in the `label` [color](#colors).

### Lean

How far the card under the cursor leans toward it, in degrees, `0` (not at all) to `15`.
Default: `6`.

### Windows

How windows look on a card, under `overview.windows`. Each fades away as a card grows into the
desktop, so `transition: zoom` still ends on the desktop as it is.

- `previews`: whether each window shows what it shows (default), or a plain tile in the
  `surface` [color](#colors). Tiles take no captures and, with `icons` and `titles`, give a
  tidy map of the workspaces. As a card zooms into the desktop its tiles fade away, so
  `transition: fade` or `rise` suits them better.
- `minimized`: when minimized windows show on their cards, which can't show what they show: as a
  tile in the `surface` [color](#colors) with their app's icon and title, where they are
  restored to, over the other windows. `search` (default) shows those a search finds, `always`
  every one, and `hidden` none, nor does a search find them. Picking one restores it.
- `gap`: space each window gives up all round, shrinking about its middle, in logical pixels on
  the card, `0` to `24`: twice this between windows that touch. Default: `0`.
- `corner_radius`: radius of the windows' corners on the card, `0` to `48`; unset (default) as
  Windows rounds them. Their borders follow.
- `icons`: whether each window shows its app's icon. Default: `false`.
- `titles`: whether each window shows its title, cut short to fit. Default: `false`.
- `badge_size`: height of the icon and title's badge, `16` to `64`. Default: `28`.
- `badge_position`: where on its window the badge goes, across its middle: `top`, `middle` or
  `bottom` (default).

The badge is drawn in the `surface` and `text` [colors](#colors).

```yaml
overview:
  windows:
    gap: 6
    corner_radius: 10
    icons: true
    titles: true
    badge_position: "middle"
```

### Exposé

Spreads the windows on a card out side by side, so none covers another, under
`overview.windows.expose`. They glide between there and where they sit on the desktop as the
overview opens and closes. It works with every layout, preset and dock; `style` turns it on.

- `style`: how the windows are arranged, none larger than on screen:
  - `"off"` (default): where they sit on the desktop.
  - `"cluster"`: all shrunk alike, each about where it sits, pushed apart only as far as needed.
    Many windows on one spot, as a stack's tabs, go in the grid instead when that shows them
    much larger.
  - `"grid"`: in even cells, in reading order.
  - `"rows"`: in rows, all as tall as each other.
- `cards`: `"all"` (default) spreads every card, `"selected"` only the one selected on each
  screen, its windows moving apart as you select it.
- `gap`: space between windows, in logical pixels on a card of full size, shrinking with the
  card, `0` to `120`. Default: `32`. [`windows.gap`](#windows) adds to it.
- `max_size`: the part of the card the windows take at most, `0.3` to `1`. Default: `0.92`.
- `small_window_boost`: how much a `cluster` grows small windows against large ones, never past
  their own size, `0` (default) to `0.6`.
- `stack_tabs`: whether a stack's hidden tabs show too, each as a window, and a search finds
  them. Default: `true`.
- `lift`: how much the selected window grows, `0` to `0.3`. Default: `0.03`.
- `arrow_keys`: `"windows"` (default) goes from window to window with the arrows, and past a
  card's last one to the card beside it; `"cards"` only from card to card.
- `motion`: how windows move to their places as those change (a window opens, a search gathers,
  a card is selected): `"smooth"` (default), `"snappy"`, `"bouncy"` or `"none"`. Opening and
  closing follow [`transition`](#transition) and [`easing`](#easing).
- `search`: `"gather"` (default) spreads the windows a search finds over the card anew as you
  type, larger as fewer are left, while the rest shrink and fade out; a card without any keeps
  its windows. `"stay"` leaves every window where it is, misses looking as
  [`search.misses`](#search) has it.
- `miss_scale`: the size a search's misses shrink to on a spread card, `0` to `1`. Default:
  `0.8`; `1` for no change.

Dropping a window on a spread one puts it beside that window, as anywhere. In the `F2` panel.

The selected workspace large, its windows spread, under a strip of the others:

```yaml
overview:
  windows:
    corner_radius: 10
    icons: true
    titles: true
    expose:
      style: "cluster"
      cards: "selected"
      small_window_boost: 0.3
      motion: "bouncy"
  layout:
    card_size: [0.72, 0.72]
    front: { y: 0.07 }
    after:
      - { x: 0.07, y: -0.4, scale: 0.18 }
      - { x: 0.21 }
```

Or keep it beside your own as a [preset](#presets), with everything above under
`overview.presets.expose`, and bind `toggle-overview --preset expose`.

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

`open` and `close` can each have their own `duration_ms` and `easing` too; see
[Duration](#duration).

`open.from` and `close.to` aren't in the `F2` panel; the rest are.

### Easing

The curve motions ease along: the transition, cards moving along as the selection changes, and
states. `open`, `close` and `moves` can each take their own; see [Duration](#duration).

- `smooth` (default): a soft start and a long, gentle settle.
- `snappy`: most of the way at once, then settling.
- `gentle`: slow at both ends.
- `linear`: even speed throughout.
- A cubic Bézier's `[x1, y1, x2, y2]`, as in CSS, e.g. `[0.3, 0, 0.2, 1]`. `y`s past `0` or `1`
  overshoot and come back.
- A spring: `"spring"`, or `"spring(damping_ratio, stiffness, epsilon)"`, whose arguments may
  also be named and left out, e.g. `"spring(damping_ratio=0.6)"`. `damping_ratio` `1` (default)
  settles as fast as it can without going past; less bounces, more creeps in. `stiffness`
  (default `800`) makes it quicker; `epsilon` (default `0.0001`) is how close counts as there,
  bigger ending sooner. Same as the [animations' springs](./Animations.md#spring).

A spring takes as long as it takes to settle, not `duration_ms`, unless that is `0`, which is
still instant. It can't be paused halfway and picked up with its speed: a move that starts while
another is under way starts the spring again from where the card is.

```yaml
overview:
  transition: "rise"
  easing: [0.2, 1.3, 0.3, 1]
  # Cards bounce as the selection moves.
  moves:
    easing: "spring(0.6, 300, 0.001)"
```

### Duration

- `duration_ms`: length of the overview's motions, `0` (instant) to `1500`. Default: `380`.
- `open.duration_ms`, `close.duration_ms`, `moves.duration_ms`: lengths of the opening, the
  closing, and moves within the open overview (selecting, hovering, searching), `0` to `1500`;
  unset (default) for `duration_ms`.
- `open.easing`, `close.easing`, `moves.easing`: their curves, as [Easing](#easing); unset
  (default) for `easing`.

```yaml
overview:
  duration_ms: 380
  easing: "smooth"
  # Quick out of the way as it closes.
  close: { duration_ms: 200, easing: "snappy" }
  # Springy as the selection moves.
  moves: { easing: "spring(0.7, 500)" }
```

`close_duration_ms` is gone; it is `close.duration_ms` now.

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
- `gather`: whether the cards with hits close up, laid out as if they were the only ones, while
  the rest go out of sight. With [`center`](#layout) they sit in the middle. The arrow keys then
  step through the hits alone. Default: `false`. With no window found on any screen, every card
  stays where it is.
- `hit_outline`: thickness of the line round each window a search finds, `0` (none) to `12`, as
  thick whatever the card's size. Default: `2`.
- `hit_color`: its color, hex; unset (default) for `accent`.
- `no_match_color`: color of the box's text while it finds nothing, and says "No matches".
  Default: `"#f38ba8ff"`.
- `shake`: whether the box shakes as what you type finds nothing. Default: `true`.

To move, shrink or turn cards by whether they hold a hit, see [States](#states). States apply
to gathered cards too, from where they gather.

A bookshelf whose search pulls the hits together, half out of the shelf. With `center`, the
gathered hits sit in the middle too:

```yaml
overview:
  layout:
    follow_selection: false
    center: true
    hide_backs: false
    card_size: [0.36, 0.56]
    shown: 12
    front: { turn: 84 }
    after:
      - { x: 0.1, turn: 80 }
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
- `surface`: behind a window without a picture yet, the search box, and windows' badges. Default: `"#2a2a30ff"`.
- `text`: Default: `"#f2f2f5ff"`.
- `subtext`: secondary text, e.g. the search's hit count. Default: `"#b4b4bcff"`.
- `label`: the cards' names. Default: unset, as `text`.

```yaml
overview:
  look:
    colors:
      accent: "accent"
      surface: "#2a2a30ff"
```

### Outline

A line round the selected card, inside its edge, under `look.outline`.

- `width`: `0` (none, default) to `12`.
- `color`: hex; unset (default) for `accent`.

### Shadow

A soft shadow under each card, under `look.shadow`. A card bent by `layout.swing_center` casts
none.

- `opacity`: how dark, `0` (none, default) to `1`.
- `blur`: how far it spreads, `0` to `80`. Default: `24`.
- `offset`: how far it falls `[right, down]`, each `-80` to `80`. Default: `[0, 8]`.
- `color`: hex. Default: `"#000000ff"`.

### Backdrop

What shows behind the cards, under `look.backdrop`, under `dim`'s shade. The cards keep the
sharp wallpaper.

- `blur`: how much the wallpaper blurs, `0` (sharp, default) to `100`.
- `color`: hex, in place of the wallpaper; unset (default) for the wallpaper.

### Panel

A rounded panel under the cards, round where they rest, under `look.panel`. It fades in and out
with the backdrop and glides along as a layout that follows the selection turns.

- `color`: its fill, hex; unset (default) for no panel.
- `padding`: space between its edges and the cards, `0` to `120`. Default: `24`.
- `corner_radius`: `0` to `64`. Default: `20`.
- `header`: whether its top shows the selected window's title, or the selected workspace's
  name, in `text`. Room for it is kept above the cards. Shown even without a `color`.
  Default: `false`.
- `header_size`: height of the header's text, `8` to `40`. Default: `16`.

```yaml
overview:
  label_position: "inside_bottom"
  windows:
    previews: false
    icons: true
    titles: true
  transition: "rise"
  look:
    colors:
      label: "#ffffffcc"
    outline:
      width: 3
    shadow:
      opacity: 0.45
      blur: 30
      offset: [0, 10]
    backdrop:
      blur: 40
    panel:
      color: "#1c1c20b3"
      padding: 28
      corner_radius: 24
      header: true
```

## Moving from the old overview

The old overview, with its named layouts, is gone. Configs written for it still load, but its
settings are no longer read: `layout` with a name (it is now a [map](#layout)), `engine`, `layouts`, `search_hint`, `wallpaper`, `animation`, `effects`,
`look.window_highlight`, and `look.colors.caption` and `look.colors.search`. Delete them, or
the config lists them as unknown keys. The keys that were under `v2:` now go straight under
`overview:`, as above. `toggle-overview --layout <name>` opens the overview without the layout:
use `--preset <name>` with one of your [presets](#presets).
