# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys.

```yaml
overview:
  # ...
```

Lengths here are plain numbers of logical pixels, e.g. `gap: 24`, not `"24px"`.

## Layout

### Layout

The layout `toggle-overview` opens on. `Tab` goes through them while it is open.

- `expose`: the shown workspace's windows gathered in the middle, every stack tab and minimized
  window included. Default.
- `activities`: the shown workspace large, as laid out.
- `stack`: every workspace at the same size, top to bottom.

```yaml
overview:
  layout: "activities"
```

`toggle-overview --layout <layout>` opens on another layout.

### Workspace row

The row of the other workspaces in `expose` and `activities`.

- `compact`: a slim strip, as macOS and Windows show their desktops. Default.
- `shown`: larger miniatures.
- `hidden`: left out. Arrows, the wheel and `alt+<digit>` still go through workspaces.

```yaml
overview:
  workspace_row: "shown"
```

`expose.workspace_row` gives `expose` a row of its own (see [Exposé](#exposé)).

### Search hint

Show the "Type to search" field along the bottom. Typing searches either way, and `F1` shows the
shortcuts. Default: `false`.

```yaml
overview:
  search_hint: true
```

### Strip view

How much of a [scrolling](Workspaces.md#scrolling-layout) workspace `activities` shows large.

- `visible`: the columns on screen. Default.
- `whole`: the whole strip, scaled to fit.

```yaml
overview:
  strip_view: "whole"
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

## Exposé

How `expose` lays out the windows, under `overview.expose`.

### Size and spacing

- `largest`: most of the room's width and height the windows take together, `0.6` to `1`.
  Default: `0.94`.
- `margin`: space kept free along the screen's edges, `8` to `120`. Default: `32`.
- `gap`: least space between windows. Default: `24`.

```yaml
overview:
  expose:
    largest: 0.94
    margin: 32
    gap: 24
```

### Arrange

- `cluster`: one group in the middle, each window about where it sits on screen, all scaled
  alike. Default.
- `grid`: even cells in reading order, so sizes stay most alike.
- `rows`: rows, as GNOME's overview has them, small windows grown against tall ones.

```yaml
overview:
  expose:
    arrange: "grid"
```

### Small windows

- `small_window_boost`: how much `cluster` grows small windows against large ones, `0` (off) to
  `0.6`. Default: `0`.
- `readable_floor`: smallest window scale before a crowded workspace switches to `rows`, `0`
  (off) to `0.7`. Default: `0`.

```yaml
overview:
  expose:
    small_window_boost: 0.3
    readable_floor: 0.2
```

### Titles and icons

- `titles`: `hover` shows the title of the picked window only (default); `always` of every
  window.
- `app_icons`: each window's app icon, large in its middle. Default: `false`.

```yaml
overview:
  expose:
    titles: "always"
    app_icons: true
```

### Minimized windows

- `inline`: with the other windows, as large as where they restore to. Default.
- `shelf`: in a row of small previews along the bottom.

```yaml
overview:
  expose:
    minimized: "shelf"
```

### Search

- `search_mode`: how a search shows. `spread` spreads the matches out alone (default), `dim`
  fades the rest where they are, and `shelf` gathers the matches and puts the rest on a shelf
  along the bottom.
- `search_scope`: `workspace` shows the shown workspace's matches (default); `all` those of every
  workspace on the monitor, each tagged with its workspace.

```yaml
overview:
  expose:
    search_mode: "shelf"
    search_scope: "all"
```

### Keys

All off by default.

- `hints`: `alt` shows a letter on each window while `alt` is held; `alt` + the letter picks it.
  Default: `off`.
- `peek_key`: `ctrl` enlarges the picked window while `ctrl` is held. Default: `none`.
- `release_picks`: letting go of the modifier of the keybinding that opened the overview (e.g.
  `alt` of `alt+w`) picks the selected window, as Alt+Tab does, once the selection moved.
  Default: `false`.

```yaml
overview:
  expose:
    hints: "alt"
    peek_key: "ctrl"
    release_picks: true
```

### Exposé row

- `workspace_row`: `inherit` takes [`workspace_row`](#workspace-row) (default); or `compact`,
  `shown` or `hidden`.
- `workspace_row_position`: the edge it sits along: `top` (default), `bottom`, `left` or `right`.

```yaml
overview:
  expose:
    workspace_row: "hidden"
    workspace_row_position: "bottom"
```

## Activities

How `activities` frames the large workspace, under `overview.activities`.

- `margin`: space kept free around the large view, `8` to `120`. Default: `48`.
- `workspace_row_position`: the edge the row sits along: `top` (default), `bottom`, `left` or
  `right`.

```yaml
overview:
  activities:
    margin: 48
    workspace_row_position: "left"
```

## Stack

How `stack` shows the workspaces, under `overview.stack`.

- `zoom`: how large a workspace shows, as a part of the screen's width, `0.2` to `0.9`. Default:
  `0.5`.
- `direction`: `vertical` stacks them top to bottom (default); `horizontal` side by side, each as
  wide as its strip.
- `gap`: space between workspaces, `0` to `200`. Default: `28`.
- `names`: where each workspace's name goes: `beside` (default), `above`, `below` or `hidden`.
- `neighbour_opacity`: opacity of the workspaces but the selected one, `0.2` to `1`. Default: `1`.
- `neighbour_scale`: their size against the selected one, `0.7` to `1`. Default: `1`.
- `open_style`: the stack's own open and close: `inherit` takes
  [`animation.style`](#open-and-close) (default); or `zoom`, `fade`, `none`, or `cascade`, a zoom
  that brings the workspaces in one after another, outward from the selected one.

```yaml
overview:
  stack:
    zoom: 0.5
    direction: "horizontal"
    names: "above"
    neighbour_opacity: 0.6
    neighbour_scale: 0.9
    open_style: "cascade"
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

- `switch`: how `activities` changes the workspace it shows large. `slide` slides the new one in
  from the side its miniature is on (default), `fade` fades one into the other, and `miniature`
  flies the new one's windows out of its miniature.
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
- `lean`: how far a hovered card leans toward the cursor. Default: `0`.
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
