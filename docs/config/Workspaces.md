# Workspaces

Options in `workspaces.yaml`: `general.dynamic_workspaces`, `general.default_layout`,
`layouts`, `special_workspace` and `workspaces`.

## Workspaces

A list of the workspaces that always exist, in order.

```yaml
workspaces:
  - name: "1"
  - name: "2"
    display_name: "Web"
    bind_to_monitor: 1
    keep_alive: true
    layout: "scrolling"
```

### Name

What commands call the workspace, e.g. `focus --workspace 1`. Must be unique. Also its label in
status bars and the overview, unless `display_name` is set.

```yaml
workspaces:
  - name: "1"
```

### Display name

Label for status bars and the overview. Need not be unique. Default: the `name`.

```yaml
workspaces:
  - name: "1"
    display_name: "Web"
```

### Bind to monitor

Keep the workspace on this [monitor](README.md#values) whenever it is connected: a name, or a
number from `0`, left to right. Named, the workspace goes back to it wherever you plug it in. If
several match, it means the leftmost. Default: unset.

```yaml
workspaces:
  - name: "1"
    bind_to_monitor: 0
  - name: "6"
    bind_to_monitor: "DEL40A3"
```

### Keep alive

Keep the workspace while it is empty and not on screen. Otherwise an empty workspace is removed
when you leave it, and made again when you go back. Default: `false`.

```yaml
workspaces:
  - name: "1"
    keep_alive: true
```

### Layout

How the workspace tiles its windows, overriding [Default layout](#default-layout). See
[Layouts](../layouts.md).

```yaml
workspaces:
  - name: "3"
    layout: "dwindle"
```

## Dynamic workspaces

Make workspaces beyond the list on demand, e.g. with `focus --next-empty-workspace` (`alt+n`)
once every listed one is in use. Each is named with the next free number (`10` after the
default `1` to `9`) and removed once empty. See
[Dynamic workspaces](../dynamic-workspaces-and-urgency.md#dynamic-workspaces). Default: `true`.

```yaml
general:
  dynamic_workspaces: true
```

## Default layout

Layout of workspaces without their own `layout`. `set-layout <layout>` changes the focused
workspace's layout at runtime.

- `split`: new windows tile beside the focused one; `toggle-tiling-direction` (`alt+v`) picks
  whether the next goes beside or below. Default.
- `dwindle`: each new window halves the focused one along its longer side.
- `scrolling`: each window is a column on a strip that scrolls sideways.

```yaml
general:
  default_layout: "scrolling"
```

## Scrolling layout

Options of the `scrolling` layout. See [Layouts](../layouts.md#scrolling) for how it behaves
and its commands.

```yaml
layouts:
  scrolling:
    # ...
```

### Default column width

Width of a new column: a percentage of the workspace, pixels, or `"window"` to keep the width
the window opened at. Default: `"50%"`.

```yaml
layouts:
  scrolling:
    default_column_width: "window"
```

### Preset column widths

Widths `cycle-column-width` (`alt+c`) steps through. Default: `["33.333%", "50%", "66.667%"]`.

```yaml
layouts:
  scrolling:
    preset_column_widths: ["25%", "50%", "75%", "100%"]
```

### Preset window heights

Heights `cycle-window-height` (`alt+shift+c`) steps through, for windows sharing a column.
Default: `["33.333%", "50%", "66.667%"]`.

```yaml
layouts:
  scrolling:
    preset_window_heights: ["33.333%", "50%", "66.667%"]
```

### Center focused column

When focusing a column scrolls it to the middle.

- `never`: scroll just far enough to show it. Default.
- `always`: keep the focused column in the middle.
- `on_overflow`: center it only when it doesn't fit on screen beside the column focused before.

```yaml
layouts:
  scrolling:
    center_focused_column: "on_overflow"
```

### Always center single column

Keep the only column of a workspace in its middle, rather than at the left. Default: `false`.

```yaml
layouts:
  scrolling:
    always_center_single_column: true
```

### Default column display

How a column shows windows that join it.

- `normal`: one above the other. Default.
- `tabbed`: as the tabs of a stack, one at a time.

`toggle-column-tabbed-display` (`alt+b`) switches the focused column.

```yaml
layouts:
  scrolling:
    default_column_display: "tabbed"
```

### Focus follows cursor max scroll

With [focus follows cursor](General.md#focus-follows-cursor), how far hovering a column may
scroll the strip to focus it, as a length. `"0%"` only focuses columns fully on screen. Default:
unset, no limit.

```yaml
layouts:
  scrolling:
    focus_follows_cursor_max_scroll: "0%"
```

### Click to scroll

A click on a column partly off screen only focuses it and scrolls it into view, so the click
can't press a button or select text as the column slides in. Off lets the click through.
Default: `true`.

```yaml
layouts:
  scrolling:
    click_to_scroll: false
```

### Struts

Room kept free at the left and right of the workspace, as lengths. Columns fit between the
struts, so the columns beside them peek out there. Default: `"0px"` each.

```yaml
layouts:
  scrolling:
    struts:
      left: "64px"
      right: "64px"
```

## Special workspace

A scratch workspace shared by all monitors, summoned onto the focused one with
`focus --special-workspace` (`alt+-`). Windows go there with `move --special-workspace`
(`alt+shift+-`). See [Special workspace](../special-workspace.md).

```yaml
special_workspace:
  # ...
```

### Name

What commands call it, e.g. `move --workspace special` in a window rule. Must not be a number,
nor the name of a workspace in `workspaces`. Default: `"special"`.

```yaml
special_workspace:
  name: "special"
```

### Display name

Label for status bars and the overview. Default: the `name`.

```yaml
special_workspace:
  display_name: "Scratch"
```

### Layout

`scrolling` (default), `split` or `dwindle`.

```yaml
special_workspace:
  layout: "scrolling"
```
