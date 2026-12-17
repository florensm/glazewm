# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys. `F2` in the open overview changes
most of them while you watch, and saves them back here (see [Settings](../overview.md#settings)).

```yaml
overview:
  # ...
```

Lengths here are plain numbers of logical pixels, e.g. `gap: 24`, not `"24px"`.

## Layouts

The overview has no fixed layouts: you name your own under `overview.layouts`, as many as you
like, and `Tab` goes through them in the order written. Each layout is two choices plus optional
settings:

- [`workspaces`](#workspaces): where the workspaces go.
- [`windows`](#windows): how the selected workspace's windows show.

```yaml
overview:
  layout: "mine"        # the one `toggle-overview` opens on
  layouts:
    mine:
      workspaces: "bottom"
      windows: "spread"
    scroll:
      workspaces: "horizontal"
      windows: "normal"
      zoom: 0.7
```

Without `layouts`, the overview has one, `expose`, as in the
[sample config](../../resources/assets/sample-config/overview.yaml). Writing `layouts` replaces
it, so keep it if you still want it. A layout written as just its name (`grid:`) takes every
default: a spread exposé under a slim top row.

A setting a layout doesn't use is ignored, e.g. `zoom` with the workspaces on an edge. Every
setting goes with every other.

### Layout

Name of the layout `toggle-overview` opens on. Default: `"expose"`.

```yaml
overview:
  layout: "activities"
```

`toggle-overview --layout <name>` opens on another one, or switches to it while open.

### Workspaces

Where a layout puts the workspaces.

- `top` (default), `bottom`, `left`, `right`: small previews along that edge (a column on the
  left or right), the selected workspace large in the rest of the screen.
- `hidden`: only the selected workspace. Arrows, the wheel and `alt+<digit>` still go through
  the others.
- `vertical`, `horizontal`: every workspace the same size, top to bottom or side by side, the
  selected one in the middle. The wheel scrolls through them.
- `grid`: every workspace the same size in a grid in the middle of the screen, as laid out. The
  arrows go along its rows and up and down them; the wheel steps through them in order. Typing
  a search lifts the selected workspace's windows into the whole grid's room, the other
  workspaces fading out, so the matches show as [`search_style`](#search) has them (`shelf`
  too); clearing the query puts them back.

### Windows

How a layout shows the selected workspace's windows.

- `spread` (default): side by side at one scale, every stack tab and minimized window included,
  to find one. In a `vertical` or `horizontal` list, the selected workspace's windows lift off
  its card and spread over it; the other cards stay pictures. In a `grid`, they spread over the
  whole grid's room, as a search spreads them.
- `normal`: as laid out on screen, so a window dropped there lands where it will.

### General settings

- `margin`: space kept free along the screen's edges, `8` to `120`. Default: `32`.
- `open_style`: the layout's own open and close: `inherit` takes
  [`animation.style`](#open-and-close) (default); or `zoom`, `fade`, `none`, or `cascade`, a zoom
  that brings the workspaces in one after another, outward from the selected one (along an edge,
  the row's previews).

### Workspaces on an edge

- `workspace_size`: `small` (default), a slim strip as macOS and Windows show their desktops, or
  `large`.
- `scrolling_strip`: how much of a [scrolling](Workspaces.md#scrolling-layout) workspace shows
  large with `windows: "normal"`: `visible`, the columns on screen (default), or `whole`, the
  whole strip scaled to fit.

```yaml
overview:
  layouts:
    side:
      workspaces: "left"
      windows: "normal"
      workspace_size: "large"
      scrolling_strip: "whole"
```

### Workspaces in a list

These go for a `grid` too, but for `zoom`.

- `zoom`: how large the selected workspace shows, as a part of the screen's width, `0.2` to
  `0.9`. Default: `0.5`.
- `workspace_gap`: space between workspaces, `0` to `200`. Default: `28`.
- `workspace_names`: where each workspace's name goes: `beside` (default; above it in a
  `horizontal` list, below it in a `grid`), `above`, `below` or `hidden`.
- `unselected_opacity`: opacity of the workspaces but the selected one, `0.2` to `1`. Default:
  `1`.
- `unselected_scale`: their size against the selected one, `0.7` to `1`. Default: `1`.

```yaml
overview:
  layouts:
    stack:
      workspaces: "vertical"
      windows: "normal"
      zoom: 0.8
      workspace_gap: 80
      workspace_names: "above"
      unselected_opacity: 0.8
      unselected_scale: 0.9
      open_style: "cascade"
```

### Workspaces in a grid

- `grid_columns`: columns of the grid, `1` to `12`, never more than there are workspaces.
  Default: `0`, as many as show the workspaces largest on the screen.

The grid takes the room within `margin` above the search line, its cards at most the size they
are drawn at (a little under half the screen's width), so a few workspaces don't blow up.

```yaml
overview:
  layouts:
    grid:
      workspaces: "grid"
      windows: "normal"
      grid_columns: 5
      workspace_gap: 16
      search_style: "shelf"
```

### Spread windows

How windows spread: with `windows: "spread"`, and with `normal` while a search spreads them
(`search_style: "spread"` or `search_scope: "all"`).

- `arrange`: `cluster`, one group in the middle, each window about where it sits on screen
  (default); `grid`, even cells in reading order, so sizes stay most alike; or `rows`, as GNOME's
  overview has them, small windows grown against tall ones.
- `window_gap`: least space between windows. Default: `24`.
- `max_size`: most of the room's width and height the windows take together, `0.6` to `1`.
  Default: `0.94`.
- `grow_small_windows`: how much `cluster` grows small windows against large ones, `0` (off) to
  `0.6`. Default: `0`.
- `rows_below`: window scale under which a crowded workspace switches to `rows`, `0` (never) to
  `0.7`. Default: `0`.

### Windows on their own

With the workspaces on an edge or `hidden`, whether the windows are `spread` or `normal`; in a
list, with `windows: "spread"`; `pick_on_release` in every layout.

- `window_titles`: `hover` shows the title of the picked window only (default); `always` of
  every window.
- `app_icons`: each window's app icon, large in its middle. Default: `false`.
- `minimized_windows`: `inline`, with spread windows, as large as where they restore to
  (default; `normal` windows leave them out, having no place for them); or `shelf`, in a row of
  small previews along the bottom, the rest laid out above it.
- `search_style`: `spread` spreads the matches out alone (default), `normal` windows too; `dim`
  fades the rest where they are; and `shelf` puts the rest on a shelf along the bottom, the
  matches gathered above it, or laid out there. The search box lists the matches only for
  `normal` windows with `dim`, which show them where they are.
- `search_scope`: `workspace` shows the selected workspace's matches (default); `all` gathers
  those of every workspace on the monitor too, spread, each tagged with its workspace.
- `letter_hints`: `alt` shows a letter on each window while `alt` is held; `alt` + the letter
  picks it. Default: `off`.
- `enlarge_key`: `ctrl` enlarges the picked window while `ctrl` is held. Default: `none`.
- `pick_on_release`: letting go of the modifier of the keybinding that opened the overview (e.g.
  `alt` of `alt+w`) picks the selected window, as Alt+Tab does, once the selection moved.
  Default: `false`.

```yaml
overview:
  layouts:
    expose:
      workspaces: "bottom"
      windows: "spread"
      workspace_size: "large"
      arrange: "cluster"
      search_style: "shelf"
      search_scope: "all"
```

### Moving from the old settings

`overview.workspace_row`, `strip_view`, `expose`, `activities` and `stack` are gone; the WM
names any left in the config as unknown on load. Each now belongs to a layout:

| Old | New, in a layout |
| --- | --- |
| `workspace_row: compact` / `shown` / `hidden` | `workspace_size: small` / `large`, or `workspaces: hidden` |
| `expose.workspace_row_position`, `activities.workspace_row_position` | `workspaces: top` / `bottom` / `left` / `right` |
| `strip_view` | `scrolling_strip` |
| `expose.gap`, `largest`, `small_window_boost`, `readable_floor` | `window_gap`, `max_size`, `grow_small_windows`, `rows_below` |
| `expose.titles`, `minimized`, `search_mode` | `window_titles`, `minimized_windows`, `search_style` |
| `expose.hints`, `peek_key`, `release_picks` | `letter_hints`, `enlarge_key`, `pick_on_release` |
| `stack.direction` | `workspaces: vertical` / `horizontal` |
| `stack.gap`, `names`, `neighbour_opacity`, `neighbour_scale` | `workspace_gap`, `workspace_names`, `unselected_opacity`, `unselected_scale` |
| `expose.margin`, `activities.margin`, `arrange`, `app_icons`, `search_scope`, `stack.zoom`, `open_style` | Same name |

### Search hint

Show the "Type to search" field along the bottom, in every layout. Typing searches either way,
and `F1` shows the shortcuts. Default: `false`.

```yaml
overview:
  search_hint: true
```

### Engine

Which overview opens: `classic` (default), or `v2`, the overview being rebuilt on live window
captures with every motion run by the compositor. `v2` is unfinished; its settings are under
`v2` below, and the rest of this page is the classic overview's. A change takes effect on the
next open.

```yaml
overview:
  engine: "v2"
```

### v2

How overview v2 looks. It shows every workspace of each monitor as a live card, laid out by `layout`, over
the wallpaper dimmed. It zooms out of the displayed workspace on open, and into the picked one
on close; the windows of the displayed workspace show from the first frame, and every window's
live picture keeps running a few seconds after a close, so a quick reopen shows them at once.

Picking: the arrow keys and the wheel move the selection, ringed in the accent color, between
cards; the cursor selects the card and window under it, and the card leans toward it. `Enter`
or a click goes to what is selected (the window, else the workspace), `Alt` + a digit to that
workspace, and a click off every card, `Escape` or the `toggle-overview` key closes without a
pick, as does clicking another window. While it is open, the WM's keybindings act on the
selection, as in the classic overview: e.g. `alt+shift+q` closes the selected window.

Search: typing searches every window's title and app name (each word must match), and the
workspaces' names. Windows it misses go grey and fade on their cards, which stay where they
are; the best match is selected, so `Enter` goes to it. A box at the top of the screen shows
the query and how many windows match. `Backspace` takes a character back, `Ctrl` +
`Backspace` a word, and the first `Escape` clears the search.

Dragging: drag a window off its card and drop it on another card to move it to that workspace,
where it lands beside the window under the cursor, as dropping it on the desktop would put it;
dropped on its own card, it moves there. A workspace not active yet just takes it. Dropped off
every card, it stays where it was.

Monitors: each monitor shows its own workspaces. The arrow keys go on to the monitor beside
past a screen's left or right edge, and the search box follows the selection to its screen.

Settings: `F2` opens the settings panel on the screen with the selection, listing v2's settings
below and those it shares with the classic overview (the hot corner, the corner radius, the font
and the colors). `↑` `↓` select, `←` `→` change, `Enter` saves into the config files,
`Backspace` undoes a setting, and `Escape` or `F2` closes it. Changes show at once. Its cards' corners and names take `corner_radius`, `font_family` and the text color from the
classic settings. Lengths are logical pixels.

- `layout`: how the cards are laid out.
  - `grid` (default): rows of flat cards.
  - `curve`: the grid on the inside of a curved wall, like a curved monitor, each card bent
    with it.
  - `carousel`: a ring turning about the upright axis, each card bent to the ring. The
    selected card turns to the front; the arrow keys and the wheel turn the ring, and a click
    on a card beside the front one turns it to the front (a click on the front one picks).
  - `coverflow`: a row, the selected card flat in the middle and the rest turned toward it,
    moved as the carousel.
- `grid_columns`: columns of `grid` and `curve`, `1` to `12`. `0` (default) picks the most
  that show the cards largest.
- `gap`: space between cards, `0` to `200`. Default: `40`.
- `margin`: space kept free along the screen's edges, `0` to `300`. Default: `64`.
- `dim`: how dark the wallpaper turns, `0` to `1`. Default: `0.45`.
- `duration_ms`: length of the zoom in and out, `0` (instant) to `1500`. Default: `380`.
- `label_size`: height of a workspace's name under its card, `8` to `40`. Default: `15`.
- `lean`: how far the card under the cursor leans toward it, in degrees, `0` (not at all) to
  `15`. Default: `6`.

```yaml
overview:
  engine: "v2"
  v2:
    layout: "grid"
    grid_columns: 0
    gap: 40
    margin: 64
    dim: 0.45
    duration_ms: 380
    label_size: 15
    lean: 6
```

### Hot corner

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

Rounding of the cards and the framed wallpaper's panel. The windows on them round by it too, at
most a few pixels. `0` for square. Default: `14`.

```yaml
overview:
  look:
    corner_radius: 0
```

### Font family

Falls back to Segoe UI where it isn't installed. Default: `"Segoe UI Variable Text"`.

```yaml
overview:
  look:
    font_family: "Segoe UI Variable Text"
```

### Colors

`accent` takes any [color](Colors.md); the rest take hex.

- `accent`: rings and highlights. Default: the focused window's border color.
- `card`: workspace cards. Default: `"#1c1c20e6"`.
- `surface`: hovered cards, and windows without a preview. Default: `"#2a2a30ff"`.
- `caption`: the strip under a window's title. Default: `"#141418c7"`.
- `text`: Default: `"#f2f2f5ff"`.
- `subtext`: secondary text, e.g. the search's hit count. Default: `"#b4b4bcff"`.
- `search`: what matched, in the search results. Default: `"#89b4faff"`.

```yaml
overview:
  look:
    colors:
      accent: "accent"
      card: "#1c1c20e6"
      search: "#89b4faff"
```

### Window highlight

What marks the picked window.

- `style`: `ring` (default), `glow` (fading out from its edge) or `none` (only its title shows).
- `width`: the ring's thickness or the glow's reach. Default: `2`.
- `gap`: space between the window and the mark. Default: `0`.

```yaml
overview:
  look:
    window_highlight:
      style: "glow"
      width: 12
      gap: 0
```

## Wallpaper

What shows behind the overview, under `overview.wallpaper`.

### Style

- `framed`: the desktop shrinks onto a rounded panel of sharp wallpaper. Default.
- `blurred`: the wallpaper blurred and tinted over the whole screen.

```yaml
overview:
  wallpaper:
    style: "blurred"
```

### Framed

- `color`: around the panel. Any [color](Colors.md), e.g. `"accent"`. Default: `"#141416ff"`.
- `padding`: wallpaper showing around the windows on the panel. Default: `16`.
- `shadow`: whether the panel casts a shadow. Default: `true`.

The panel's rounding is [`look.corner_radius`](#corner-radius).

```yaml
overview:
  wallpaper:
    style: "framed"
    color: "accent"
    padding: 16
    shadow: true
```

### Blurred

- `blur`: how blurred. Default: `40`.
- `tint`: a hex color over the blur; its alpha sets how dark. Default: `"#00000066"`.

```yaml
overview:
  wallpaper:
    style: "blurred"
    blur: 40
    tint: "#00000066"
```

## Animation

Under `overview.animation`.

### Open and close

- `style`: `zoom` zooms everything out of the workspace on screen, and back into the one picked
  (default); `fade` fades it in from a little larger, and back out; `none` is at once.
- `easing`: pace of the open and close. Any [easing](Animations.md#easing); a spring ignores the
  durations below. Default: `"spring(1, 1200)"`.
- `open_easing`: pace of the open alone. `null` opens at `easing`'s. Default:
  `"spring(1, 1400)"`, quick off the mark so the zoom moves from its first frame.
- `open_ms`, `close_ms`: lengths in milliseconds, for a curve. `0` is instant. Default: `280` and
  `220`.
- `chrome_from`: how far open the zoom is when names and highlights start to fade in, `0` to
  `0.95`. Default: `0.3`.

```yaml
overview:
  animation:
    style: "zoom"
    open_easing: "spring(1, 1400)"
    easing: "spring(1, 1200)"
    chrome_from: 0.3
```

### Switch

- `switch`: how a layout with its workspaces on an edge changes the workspace it shows large.
  `slide` slides the new one in from the side its miniature is on (default), `fade` fades one into
  the other, and `miniature` flies the new one's windows out of its miniature. A list's spread
  windows always fly out of their card, and back into it.
- `switch_ms`: about how long cards and windows take to move to a new selection or layout. `0`
  moves them at once. Default: `260`.
- `highlight_ms`: how long highlights take to settle on what they mark next. `0` snaps them.
  Default: `140`.
- `bounce`: how far cards and windows overshoot before settling: `0` (none) to `0.8` (wobbly).
  The open and close go by `easing` instead. Default: `0`.

```yaml
overview:
  animation:
    switch: "miniature"
    switch_ms: 260
    highlight_ms: 140
    bounce: 0.3
```

### Search

What a search moves as you type: windows spreading, growing and fading, cards dimming.

- `search_easing`: any [easing](Animations.md#easing). Default: unset, which moves it as a switch
  does.
- `search_ms`: its length. `0` moves it at once. Default: `switch_ms`.

```yaml
overview:
  animation:
    search_easing: "ease_out_cubic"
    search_ms: 120
```

## Effects

Flourishes under `overview.effects`. They work, but aren't part of the overview's settled look
and may change. All are off but `window_lift` and `dim`.

- `window_lift`: how much the picked window grows, `0` to `0.15`. Default: `0.04`.
- `dim`: how much other cards dim while one is hovered, `0` to `1`. Default: `0.12`.
- `stagger_ms`: delay between cards popping in as it opens, and between the exposé's windows
  flying out. `0` sends them out as one. Default: `0`.
- `glow`: accent glow around the selected workspace. Default: `false`.
- `pulse`: the glow slowly breathes; keeps the overview drawing every frame while open. Default:
  `false`.
- `ripples`: rings out of a clicked card or one a window lands on, and into a closed window's
  spot. Default: `false`.
- `drop_particles`, `close_particles`, `open_particles`, `exit_particles`: bursts where a dropped
  window lands, off a window closed in the overview, off the shown workspace as it opens, and off
  the windows zoomed into as it closes. `"none"`, a [particle style](Animations.md#particles), or
  a list of them. Default: `"none"`.
- `jelly`: a card wobbles as a window lands on it. Default: `false`.
- `lean`: how far a hovered card leans toward the cursor, in logical pixels. It also turns in 3D
  to face the cursor, ¾° for each pixel, up to 12°: `8` shifts it 8 px and turns it 6°.
  Default: `0`.
- `squash`: how much a dragged window stretches with its speed, `0` to `1`. Default: `0`.
- `trail`: fading outlines trailing a dragged window, `0` to `8`. Default: `0`.

```yaml
overview:
  effects:
    window_lift: 0.04
    dim: 0.12
    stagger_ms: 20
    glow: true
    ripples: true
    drop_particles: ["confetti", "glints"]
    jelly: true
```
