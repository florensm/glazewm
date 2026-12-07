# Overview

Options in `overview.yaml`: the overview `toggle-overview` (`alt+w`) opens. See
[Overview](../overview.md) for how it behaves and its keys.

```yaml
overview:
  # ...
```

## Presets

[`overview-presets`](../../resources/assets/overview-presets) has ready-made looks, each a whole
`overview:` section. Copy one next to `config.yaml` and include it in place of `overview.yaml`:

```yaml
include:
  - "macos.yaml"   # Was "overview.yaml".
```

`native` (the default), `macos`, `windows`, `mission-control`, `edge-to-edge`, `frosted`,
`accent-frame`, `stacked`, `paper`, `flat-and-fast`, `playful`.

## Layout

### Layout

How it shows the workspaces. `Tab` goes through them while it is open.

- `expose`: the shown workspace's windows spread out side by side, each stack tab included.
  Default.
- `activities`: the shown workspace large, as laid out.
- `stack`: every workspace, top to bottom.

```yaml
overview:
  layout: "activities"
```

`toggle-overview --layout <layout>` opens on another layout.

### Workspace row

The other workspaces, above the large view in `expose` and `activities`.

- `compact`: a slim strip, as macOS and Windows show their desktops. Default.
- `shown`: larger miniatures.
- `hidden`: left out. Arrows, the wheel and `alt+<digit>` still go through workspaces.

```yaml
overview:
  workspace_row: "shown"
```

### Search hint

Show the "Type to search" field along the bottom. Typing searches either way, and `F1` shows the
shortcuts. Default: `false`.

```yaml
overview:
  search_hint: true
```

### Expose

How `expose` spreads the windows.

- `max_per_row`: most windows in a row; `0` for as many as shows them largest. Default: `0`.
- `gap`: space between windows, in pixels. Default: `28`.
- `arrangement`:
  - `natural`: windows keep their sizes against each other. Default.
  - `grid`: every window of a row as tall.

```yaml
overview:
  expose:
    max_per_row: 4
    gap: 28
    arrangement: "grid"
```

### Strip view

How much of a [scrolling](Workspaces.md#scrolling-layout) workspace `activities` shows.

- `visible`: the columns on screen. Default.
- `whole`: the whole strip, scaled to fit.

```yaml
overview:
  strip_view: "whole"
```

### Hot corner

A monitor corner that opens the overview when the cursor rests in it: `none` (default),
`top_left`, `top_right`, `bottom_left` or `bottom_right`.

```yaml
overview:
  hot_corner: "top_left"
```

### Hot corner delay

How long the cursor rests there first, in milliseconds. `0` opens it at once. Default: `300`.

```yaml
overview:
  hot_corner_delay_ms: 300
```

## Backdrop

### Backdrop style

What shows behind the overview.

- `framed`: the desktop shrinks onto a rounded slab of sharp wallpaper. Default.
- `blur`: the wallpaper blurred and tinted over the whole screen.

```yaml
overview:
  backdrop_style: "blur"
```

### Backdrop frame

Look of `framed`.

- `color`: around the slab. A [color](Colors.md), e.g. `"accent"`. Default: `"#141416ff"`.
- `corner_radius`: of the slab, in pixels. Default: `14`.
- `padding`: wallpaper showing around the windows on the slab, in pixels. Default: `24`.
- `shadow`: whether the slab casts a shadow. Default: `true`.

```yaml
overview:
  backdrop_frame:
    color: "accent"
    corner_radius: 14
    padding: 24
    shadow: true
```

### Backdrop blur

For `blur`: how blurred. Default: `40`.

```yaml
overview:
  backdrop_blur: 40
```

### Backdrop tint

For `blur`: a hex color over the blur; its alpha sets how dark. Default: `"#00000066"`.

```yaml
overview:
  backdrop_tint: "#00000066"
```

## Colors and text

`accent_color` takes any [color](Colors.md); the rest take hex.

### Accent color

Rings and highlights. Default: the focused window's border color.

```yaml
overview:
  accent_color: "accent"
```

### Card color

Workspace cards. Default: `"#1c1c20e6"`.

```yaml
overview:
  card_color: "#1c1c20e6"
```

### Card corner radius

Rounding of the cards and the windows on them, in pixels. `0` for square. Default: `14`.

```yaml
overview:
  card_corner_radius: 0
```

### Surface color

Hovered cards, and windows without a preview. Default: `"#2a2a30ff"`.

```yaml
overview:
  surface_color: "#2a2a30ff"
```

### Caption color

The strip under a window's title. Default: `"#141418c7"`.

```yaml
overview:
  caption_color: "#141418c7"
```

### Text color

Default: `"#f2f2f5ff"`.

```yaml
overview:
  text_color: "#f2f2f5ff"
```

### Subtext color

Secondary text, e.g. the search's hit count. Default: `"#b4b4bcff"`.

```yaml
overview:
  subtext_color: "#b4b4bcff"
```

### Search color

What matched, in the search results. Default: `"#89b4faff"`.

```yaml
overview:
  search_color: "#89b4faff"
```

### Font family

Falls back to Segoe UI where it isn't installed. Default: `"Segoe UI Variable Text"`.

```yaml
overview:
  font_family: "Segoe UI Variable Text"
```

### Window highlight

What marks the picked window.

- `style`: `ring` (default), `glow` or `none`.
- `width`: the ring's thickness or the glow's reach, in pixels. Default: `2`.
- `gap`: space between the window and the mark, in pixels. Default: `0`.

```yaml
overview:
  window_highlight:
    style: "glow"
    width: 12
    gap: 0
```

## Motion

### Zoom style

How it opens and closes.

- `zoom`: everything zooms out of the workspace on screen, and back into the one picked. Default.
- `fade`: fades in from a little larger, and back out.
- `none`: at once.

```yaml
overview:
  zoom_style: "fade"
```

### Zoom easing

Pace of opening and closing. Any [easing](Animations.md#easing); a spring ignores the durations
below. Default: `"cubic_bezier(0.22, 1, 0.36, 1)"`.

```yaml
overview:
  zoom_easing: "spring(1.0, 400, 0.0001)"
```

### Open and close duration

In milliseconds. `0` is instant. Default: `280` and `220`.

```yaml
overview:
  open_duration_ms: 280
  close_duration_ms: 220
```

### Switch style

How the large view changes workspace.

- `slide`: the new one slides in from the side its miniature is on. Default.
- `fade`: one fades into the other.
- `miniature`: the new one's windows fly out of its miniature.

```yaml
overview:
  switch_style: "miniature"
```

### Switch duration

About how long cards and windows take to move to a new selection or layout, in milliseconds.
Default: `260`.

```yaml
overview:
  switch_duration_ms: 260
```

### Highlight duration

How long highlights take to settle on what they mark next, in milliseconds. `0` snaps them.
Default: `140`.

```yaml
overview:
  highlight_duration_ms: 140
```

### Bounce

How far things overshoot before settling: `0` (none) to `0.8` (wobbly). Default: `0`.

```yaml
overview:
  bounce: 0.3
```

## Effects

Flourishes, all off by default but `window_lift`. The `playful` preset turns most on.

```yaml
overview:
  effects:
    # ...
```

- `glow`: accent glow around the selected workspace. Default: `false`.
- `pulse`: the glow slowly breathes. Default: `false`.
- `ripples`: rings out of a clicked card, and into a closed window's spot. Default: `false`.
- `drop_particles`, `close_particles`, `open_particles`, `exit_particles`: bursts where a dropped
  window lands, off a window closed in the overview, as it opens, and as it closes. `"none"` or
  [particle styles](Animations.md#particles). Default: `"none"`.
- `jelly`: a card wobbles as a window lands on it. Default: `false`.
- `stagger_ms`: delay between cards appearing as it opens. Default: `0`.
- `lean`: a hovered card leans toward the cursor, in pixels. Default: `0`.
- `dim`: other cards dim while one is hovered, `0` to `1`. Default: `0`.
- `squash`: a dragged window stretches with its speed, `0` to `1`. Default: `0`.
- `trail`: fading outlines trailing a dragged window, `0` to `8`. Default: `0`.
- `window_lift`: how much the picked window grows, `0` to `0.15`. Default: `0.025`.

```yaml
overview:
  effects:
    glow: true
    pulse: true
    ripples: true
    drop_particles: ["confetti", "glints"]
    jelly: true
    stagger_ms: 20
    lean: 6
    dim: 0.3
```
