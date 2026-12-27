# Window effects

Options in `window_effects.yaml`: borders, glow, corners, transparency, title bars, blurred
backdrops, and the look of the drop indicator.

```yaml
window_effects:
  border_position: "outside"
  hide_border_on_fullscreen: false
  reserve_border_space: true
  focused_window:
    # ...
  other_windows:
    # ...
  urgent_window:
    # ...
  drop_indicator:
    # ...
```

## Border position

Where borders are drawn.

- `outside`: around the window.
- `inside`: over the window's own edge, covering its outermost pixels. Takes no space, so with
  `0px` gaps windows touch, with only their borders between them.

Default: `inside` while the widest [border](#width) of all window states is `1px`, `outside`
otherwise. A line that thin looks uneven around a window: 2px thick beside see-through apps, or
with a gap.

```yaml
window_effects:
  border_position: "inside"
```

## Hide border on fullscreen

Drop the border while a window is fullscreen. Default: `false`. Borders on the
[`inside`](#border-position) are always dropped, as they would cover e.g. the edge of a video.

```yaml
window_effects:
  hide_border_on_fullscreen: true
```

## Reserve border space

Shrink tiled windows by the widest border, so borders sit inside each tile: flush with the screen
edge at `0px` gaps, and never over a neighbour. Off, borders reach past their window instead.
Borders on the [`inside`](#border-position) need no space, so nothing shrinks for them.
Default: `true`.

```yaml
window_effects:
  reserve_border_space: true
```

## Window states

Effects are set per state, each taking every option below:

- `focused_window`: the focused window.
- `other_windows`: every other window.
- `urgent_window`: windows that asked for attention, until focused (see
  [urgency](../dynamic-workspaces-and-urgency.md#window-urgency)). Optional; unset, they look
  like `other_windows`. When set, it replaces `other_windows` for them entirely, so repeat what
  they should keep, such as `corner_style`.

Switching between them blends with the [focus change](Animations.md#focus-change) animation.

```yaml
window_effects:
  focused_window:
    border: { enabled: true, color: "#8dbcff" }
  other_windows:
    border: { enabled: true, color: "#a1a1a1" }
  urgent_window:
    border: { enabled: true, color: "#f5a524" }
```

## Border

A ring the WM draws around the window. Works on Windows 10 too, and follows animations.

### Enabled

Default: `true`.

```yaml
window_effects:
  focused_window:
    border:
      enabled: true
```

### Color

A [color](Colors.md): hex, `"accent"`, or a palette file. Default: `"#8dbcff"` focused,
`"#a1a1a1"` other.

```yaml
window_effects:
  focused_window:
    border:
      color: "accent"
```

### Width

Thickness, as a length. Default: `"2px"`.

```yaml
window_effects:
  focused_window:
    border:
      width: "3px"
```

### Overlap

How far the ring also reaches in under the window's edge, as a length. Hidden behind a window with
an opaque edge, so the border doesn't look any wider. Fills in the edge pixel that see-through apps
(Mica, acrylic, e.g. Terminal or Explorer) leave once Windows' own border is hidden, which would
otherwise show the wallpaper between window and border. `0px` puts the ring flush against the
window. Not used by borders on the [`inside`](#border-position). Default: `"1px"`.

```yaml
window_effects:
  focused_window:
    border:
      overlap: "2px"
```

### Radius

Rounding of the ring's outer corners, as a length. Default: the window's own corner radius, plus
the width if [`outside`](#border-position), so the ring follows the window's corners.

```yaml
window_effects:
  focused_window:
    border:
      radius: "12px"
```

### Highlight

Lightens the top edge, fading down the sides, like lit glass. `0.0` (off) to `1.0`. Default:
`0.0`.

```yaml
window_effects:
  focused_window:
    border:
      highlight: 0.4
```

### Rim

A bright hairline along the ring's inner edge. `0.0` (off) to `1.0`. Default: `0.0`.

```yaml
window_effects:
  focused_window:
    border:
      rim: 0.3
```

### Glow

A soft glow of the border's color around it.

- `enabled`: default `false`.
- `reach`: how far it reaches past the border, as a length. Capped at the
  [inner gap](General.md#inner-gap), so it never covers a neighbour, and none at all when the
  gap is a percentage. Default: `"10px"`.
- `opacity`: at the border, fading out from there. `0.0` to `1.0`. Default: `0.5`.

```yaml
window_effects:
  focused_window:
    border:
      glow:
        enabled: true
        reach: "12px"
        opacity: 0.6
```

## Corner style

The window's own corners. Windows 11 only.

- `enabled`: default `true`.
- `style`:
  - `square`: default.
  - `rounded`
  - `small_rounded`
  - `default`: whatever the app asks for.

```yaml
window_effects:
  focused_window:
    corner_style:
      enabled: true
      style: "rounded"
  other_windows:
    corner_style:
      enabled: true
      style: "rounded"
```

Set it the same for every state, or corners change shape as focus moves.

## Corner radius

One radius for the window, its border and its backdrop, as a length. Overrides `corner_style`.
The border and backdrop follow it exactly; the window itself can only take Windows 11's three
styles, so it snaps to the nearest (`0` is square, up to about `4px` small, above that rounded).
Windows grows those styles with display scaling (`8px` at 100%, `12px` at 150%), and so does the
snap; set as `corner_style`, the border and backdrop grow with them.
Default: unset.

```yaml
window_effects:
  focused_window:
    corner_radius: "12px"
  other_windows:
    corner_radius: "12px"
```

## Transparency

Makes the window see-through.

- `enabled`: default `false`.
- `opacity`: `"0%"` (invisible, and so unclickable) to `"100%"`, or `0.0` to `1.0`. Default:
  `"95%"` focused, `"90%"` other.

```yaml
window_effects:
  other_windows:
    transparency:
      enabled: true
      opacity: "85%"
```

## Hide title bar

Removes the window's title bar. Can break drawing in some apps. Default: off.

```yaml
window_effects:
  focused_window:
    hide_title_bar:
      enabled: true
  other_windows:
    hide_title_bar:
      enabled: true
```

## Backdrop

Blurred wallpaper behind the window, seen through transparent apps or with `transparency` on.
Windows 10 1803 or later.

```yaml
window_effects:
  focused_window:
    transparency: { enabled: true, opacity: "90%" }
    backdrop:
      enabled: true
      tint: "#00000030"
      blur_amount: 30.0
```

Backdrops that differ only in `tint`, `opacity`, `vignette` and `parallax` share one blurred
image per monitor, which is cheaper than one each. The examples below go under a state's
`backdrop:`, as above; defaults are `focused_window`'s.

### Enabled

Default: `false`.

### Tint

A hex [color](Colors.md) over the blur; its alpha sets how strong. Default: `"#00000030"`
focused, `"#00000060"` other.

```yaml
backdrop:
  tint: "#1e1e2e80"
```

### Blur amount

How blurred. Default: `30.0`.

```yaml
backdrop:
  blur_amount: 50.0
```

### Opacity

Of the whole backdrop, `0.0` to `1.0`. Lower lets the desktop through unblurred; to tone a
bright backdrop down, prefer `vignette` or `tint`. Default: `1.0`.

```yaml
backdrop:
  opacity: 1.0
```

### Saturation

`0.0` is grayscale, `1.0` unchanged, up to `2.0`. Default: `1.2`.

```yaml
backdrop:
  saturation: 0.0
```

### Exposure

Brightness in stops; negative darkens. Default: `0.0`.

```yaml
backdrop:
  exposure: -0.5
```

### Contrast

`-1.0` to `1.0`; `0.0` unchanged. Default: `0.0`.

```yaml
backdrop:
  contrast: 0.2
```

### Highlights

Only the bright areas, `-1.0` to `1.0`; negative tames them, which helps text over a bright
wallpaper. Default: `-0.3`.

```yaml
backdrop:
  highlights: -0.5
```

### Shadows

Only the dark areas, `-1.0` to `1.0`; positive lifts them. Default: `0.1`.

```yaml
backdrop:
  shadows: 0.2
```

### Vignette

Darkens toward the window's edges, `0.0` to `1.0`. Default: `0.2` focused, `0.4` other.

```yaml
backdrop:
  vignette: 0.3
```

### Grain

Fine noise that makes the blur read as frosted glass, `0.0` to `1.0`. Default: `0.05`.

```yaml
backdrop:
  grain: 0.1
```

### Parallax

`1.0` pins the blurred image to the desktop; lower lets it drift against the window as it moves,
which reads as depth. Default: `1.0`.

```yaml
backdrop:
  parallax: 0.8
```

## Drop indicator

The highlight of where a dragged window will land. It is turned on or off in
[`window_behavior.drop_indicator`](General.md#drop-indicator), and how it moves is set in
[`animations.drop_indicator`](Animations.md#drop-indicator).

- `blur`: blur the windows it goes over, like Windows' own snap preview. The window you drag stays
  sharp. Needs Windows 11 with its transparency effects on, and pauses with energy saver. Default:
  `true`.
- `color`: the [color](Colors.md) of its faint fill. Default: the focused window's border color.
- `border`: a line along the inside of its edge.
  - `enabled`: default `true`.
  - `color`: a [color](Colors.md). Default: the drop indicator's own.
  - `width`: thickness, as a length. Default: `"2px"`.

```yaml
window_effects:
  drop_indicator:
    blur: true
    color: "accent"
    border:
      enabled: false
```
