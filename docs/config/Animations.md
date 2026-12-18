# Animations

Options in `animations.yaml`. Each kind of animation has its own section. The overview's zoom
is on [Overview](Overview.md#duration).

```yaml
animations:
  window_move:
    # ...
  workspace_switch:
    # ...
```

## Common options

Every section takes these three.

### Enabled

Whether the animation plays. Off, the change happens at once.

```yaml
animations:
  window_open:
    enabled: false
```

### Duration

`duration_ms`: how long it plays, in milliseconds. A [spring](#spring) ignores it.

```yaml
animations:
  window_move:
    duration_ms: 150
```

### Easing

The pace of the animation. One of:

- A named curve: `linear`, `ease_in`, `ease_out`, `ease_in_out`, `ease_in_cubic`,
  `ease_out_cubic`, `ease_in_out_cubic`, `snappy` (a fast start and a crisp stop), or
  `ease_out_spring` (overshoots and wobbles back).
- `cubic_bezier(x1, y1, x2, y2)`: a custom curve, as in CSS. `x` values are 0 to 1; a `y` past 1
  overshoots the target before settling. [cubic-bezier.com](https://cubic-bezier.com) draws them.
- `spring(...)`: see [Spring](#spring).

```yaml
animations:
  window_move:
    easing: "cubic_bezier(0.2, 0.0, 0.0, 1.0)"
```

#### Spring

A physical spring. It lasts as long as it takes to settle, so `duration_ms` is ignored (except
`0`, which turns it off).

- `damping_ratio`: `1` settles without bouncing; below `1` bounces, lower bounces more.
  Default: `1`.
- `stiffness`: higher is faster. Default: `800`.
- `epsilon`: how close to the end counts as settled, between 0 and 1. Default: `0.0001`.

Give them in order, by name, or not at all:

```yaml
animations:
  window_move:
    easing: "spring(damping_ratio=0.6, stiffness=400)"  # By name; bouncy.
    # easing: "spring(1.0, 800, 0.0001)"                # In order.
    # easing: "spring"                                  # All defaults.
```

## Window move

A window changing position.

- `threshold_px`: the smallest move, in pixels, that animates. Raise it on high-DPI monitors.

```yaml
animations:
  window_move:
    enabled: true
    duration_ms: 150
    easing: "cubic_bezier(0.2, 0.0, 0.0, 1.0)"
    threshold_px: 10
```

## Scroll

The columns of a [scrolling layout](Workspaces.md#scrolling-layout) moving and resizing, the
strip scrolling included. Takes `threshold_px` as above.

```yaml
animations:
  scroll:
    enabled: true
    duration_ms: 220
    easing: "spring(1.0, 800, 0.0001)"
    threshold_px: 10
```

## Window resize

A window changing size.

- `threshold_px`: as above.
- `style`: what the window shows while its size changes.
  - `fill`: the content stays its size; a growing window shows its edge color where the app
    hasn't drawn yet, a shrinking one is cut off. Default.
  - `stretch`: the content is scaled to the moving size.
  - `zoom`: as `stretch`, but scaled evenly so it keeps its proportions; what reaches past the
    window's right and bottom edges is cut off.

```yaml
animations:
  window_resize:
    enabled: true
    duration_ms: 150
    easing: "cubic_bezier(0.2, 0.0, 0.0, 1.0)"
    threshold_px: 10
    style: "fill"
```

## Window fullscreen

A window going in or out of fullscreen with `toggle-fullscreen`. Windows it covers stay put
meanwhile.

- `style`: as `window_resize`'s. Default: `zoom`, since `fill` would show the edge color over
  most of the monitor until the app has redrawn, and `stretch` squashes a tile's content to the
  monitor's proportions.
- `easing`: a sharp ease-out (e.g. `cubic_bezier(0.16, 1.0, 0.3, 1.0)`) covers most of the
  monitor in the first frame or two, which reads as a jump; the default eases in a little first.

```yaml
animations:
  window_fullscreen:
    enabled: true
    duration_ms: 250
    easing: "cubic_bezier(0.2, 0.0, 0.0, 1.0)"
    style: "zoom"
```

## Window open

A new window appearing. Windows moving aside to make room take the same duration and easing.

- `style`:
  - `zoom`: grows from its center. Default.
  - `slide_left`, `slide_right`, `slide_top`, `slide_bottom`: slides in from that edge.
  - `none`: no movement; use with `opacity_from` for a plain fade-in.
  - `flip`, `door`, `spin`: turns into place, seen in perspective (see [Turned styles](#turned-styles)).
- `opacity_from`: opacity it starts at, `0.0` to `1.0`. `1.0` doesn't fade. Default: `0.0`.
- `zoom_from`: for `zoom`, the size it grows from, `0.0` to `1.0`. Default: `0.85`.

```yaml
animations:
  window_open:
    enabled: true
    duration_ms: 250
    easing: "cubic_bezier(0.05, 0.9, 0.1, 1.05)"
    style: "zoom"
    opacity_from: 0.0
    zoom_from: 0.85
```

An easing that overshoots, like the default's, grows the window a little past its size before it
settles.

## Window close

A window closing. Windows filling the gap take the same duration, with `window_resize`'s easing.

- `style`: as `window_open`'s, played outwards: `zoom` shrinks, `slide_*` slides off that edge,
  `flip`, `door` and `spin` turn away. Default: `zoom`.
- `opacity_to`: opacity it ends at. Default: `0.0`.
- `zoom_to`: for `zoom`, the size it shrinks to. Default: `0.85`.

```yaml
animations:
  window_close:
    enabled: true
    duration_ms: 180
    easing: "ease_in_cubic"
    style: "zoom"
    opacity_to: 0.0
    zoom_to: 0.85
```

## Window minimize

A window minimizing, played backwards when it is restored (easing included, so an `ease_in`
minimize restores easing out). Only for minimizes the WM does itself, e.g. `toggle-minimized`
(`alt+m`), not the title bar's button.

- `style`, `opacity_to`, `zoom_to`: as `window_close`'s. With `flip`, `door` or `spin`, the restore
  fades in place instead: a minimized window can't be captured.

Default: off.

```yaml
animations:
  window_minimize:
    enabled: true
    duration_ms: 150
    easing: "ease_in_cubic"
    style: "zoom"
    opacity_to: 0.0
    zoom_to: 0.85
```

### Turned styles

`flip` turns the window about its vertical middle until it is edge-on, `door` swings it away about
its left edge, and `spin` turns it in its own plane while it shrinks a little. Combine them with
`opacity_from`/`opacity_to` to fade as well.

A thumbnail can't be turned, so these draw the window from a live capture of it
(`Windows.Graphics.Capture`). Its first frame takes a few frames to arrive, so an opening window
shows a moment later, and a closing one starts turning a moment later. A window that can't be
captured, e.g. an elevated app's when the WM isn't elevated, fades in place instead.

```yaml
animations:
  window_open:
    style: "flip"
  window_close:
    style: "door"
```

## Workspace switch

Going from one workspace to another.

- `style`:
  - `slide`: the workspaces slide past each other. Default.
  - `fade`: one fades into the other. Set both opacities below to `0.0`; at `1.0` nothing fades.
  - `zoom`: outgoing windows shrink into their centers, incoming ones grow out of theirs.
  - `drift`: a short slide while fading. Ignores the opacities. Suits about `150` ms.
  - `soft_zoom`: a slight scale while fading. Ignores the opacities. Suits about `150` ms.
  - `cube`: the workspaces turn as two faces of a cube, the new one coming in from the side of
    the workspace you go to. Drawn from live captures of the windows, which only this style
    uses; it waits for their first frames, a few compositions, before turning (at most 150 ms).
    Windows don't redraw while it turns. Ignores the opacities. Suits `400` to `600` ms.
  - `overview`: plays through the [overview](Overview.md): the workspace you leave shrinks into
    its card as the cards move along to the one you go to, in one motion, and that one then
    grows back up. It takes the overview's own `open` and `close` timing and look, not
    `duration_ms` and `easing`. A switch keybinding pressed meanwhile carries it on to the
    workspace it names, along `moves`' timing. A key of the overview's own (an arrow, `Escape`,
    typing) stops it there, leaving the overview open.
    Only switches by `focus` commands (`--workspace`, `--next-workspace`, `--special-workspace`
    and the like) play so; others, e.g. an app taking focus on another workspace, cut.
  - `cut`: swaps them in one frame. Ignores duration, easing and opacities.
- `overview_preset`: for `overview`, the [preset](Overview.md#presets) it plays as, e.g. a quicker
  one than you browse with. Unset (default): the one the overview opens as.
- `direction`: for `slide` and `cube`, `horizontal` (default) or `vertical`. Switches to and
  from the special workspace go vertically, unless [its own settings](#special-workspace) say
  otherwise.
- `opacity_outgoing`: opacity the old workspace ends at, `0.0` to `1.0`. Default: `1.0`.
- `opacity_incoming`: opacity the new workspace starts at. Default: `1.0`.
- `zoom_factor`: for `slide`, how far the workspaces shrink while sliding, `0.0` to `1.0`.
  `0.05` to `0.15` gives a subtle depth. For `cube`, how much further the cube draws back
  mid-turn, in its side's lengths: `0.0` keeps its near edge just on screen, `0.3` shows it
  whole. Default: `0.0`.

Through a dock along the bottom, a preset of the overview's, which still opens on `alt+w` as it
always does. About 0.4 s from one workspace to the next:

```yaml
animations:
  workspace_switch:
    style: "overview"
    overview_preset: "dock"
# overview.yaml
overview:
  presets:
    dock:
      layout:
        follow_selection: true
        card_size: [0.3, 0.34]
        shown: 5
        front: { y: 0.22, z: 0.02 }
        after:
          - { x: 0.25, y: 0.28, z: 0, scale: 0.6 }
          - { x: 0.415, y: 0.307, scale: 0.42, opacity: 0.9 }
          - { x: 0.54, y: 0.316, scale: 0.36, opacity: 0.7 }
      layout_rules: []
      dim: 0.2
      selection_dim: 0
      show_labels: false
      open: { from: { opacity: 0 }, duration_ms: 220, easing: [0.25, 1, 0.5, 1] }
      close: { to: { opacity: 0 }, duration_ms: 200, easing: [0.4, 0, 0.2, 1] }
      moves: { duration_ms: 160, easing: [0.25, 1, 0.5, 1] }
```

A cube that draws back to show itself whole, with a spring that rocks it past the end:

```yaml
animations:
  workspace_switch:
    style: "cube"
    duration_ms: 500
    easing: "spring(0.7, 220, 0.001)"
    zoom_factor: 0.3
```

```yaml
animations:
  workspace_switch:
    enabled: true
    duration_ms: 250
    easing: "cubic_bezier(0.16, 1.0, 0.3, 1.0)"
    style: "slide"
    direction: "horizontal"
    opacity_outgoing: 1.0
    opacity_incoming: 1.0
    zoom_factor: 0.0
```

```yaml
# A crossfade.
animations:
  workspace_switch:
    style: "fade"
    duration_ms: 200
    opacity_outgoing: 0.0
    opacity_incoming: 0.0
```

## Special workspace

Showing and hiding the [special workspace](../features/special-workspace.md), under
`animations.special_workspace`. It takes every key of [Workspace switch](#workspace-switch), and
plays instead of it for switches to and from the special workspace. Keys left out take their
defaults, not `workspace_switch`'s, apart from `direction`, which is `vertical` here unless set.
Unset (default), those switches play as `workspace_switch` says, going vertically.

A quick drop-down, while other workspaces turn as a cube:

```yaml
animations:
  workspace_switch:
    style: "cube"
    duration_ms: 500
  special_workspace:
    style: "drift"
    duration_ms: 160
    easing: "ease_out_cubic"
```

`enabled: false` here shows and hides it at once, while other switches still play.

## Focus change

Borders and backdrops blending between their focused and unfocused looks as focus moves.
Transparency still switches at once.

```yaml
animations:
  focus_change:
    enabled: true
    duration_ms: 150
    easing: "ease_out"
```

## Particles

Bursts of particles on events. Each event takes `"none"`, a style, or a list of styles that
burst together. Styles: `sparks`, `dust`, `embers`, `confetti`, `glints`, `bubbles`.

```yaml
animations:
  particles:
    on_open: ["confetti", "glints"]
    on_close: "dust"
```

### Events

- `on_resize`: off the edges a resize moved, as it lands.
- `on_move`: off the side of a moved window facing the way it went, as it lands.
- `on_open`: off a new window's edges, once it is in place.
- `on_close`: off a window's edges where it closed.
- `on_focus`: off the edges of the window that gets focus.
- `on_workspace_switch`: off the windows of the new workspace (or the middle of an empty one), as
  the switch lands.

All default to `"none"`.

### Color

A hex [color](Colors.md) for every burst. Default: each window's border
color.

```yaml
animations:
  particles:
    color: "#ffd27f"
```

### Size

Diameter of a particle, as a length. Default: `"5px"`.

```yaml
animations:
  particles:
    size: "5px"
```

### Density

How many particles, as a multiple of each style's own amount, up to `4`. Default: `1.0`.

```yaml
animations:
  particles:
    density: 2.0
```

### Duration

`duration_ms`: about how long a particle lasts. Default: `650`.

```yaml
animations:
  particles:
    duration_ms: 650
```
