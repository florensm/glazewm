# General

Options in `config.yaml`: `general`, `gaps` and `window_behavior`. `general.dynamic_workspaces`
and `general.default_layout` are on [Workspaces](Workspaces.md).

## General

```yaml
general:
  # ...
```

### Startup commands

Commands to run once the WM has started, e.g. to launch a status bar. Any WM command works;
`shell-exec` runs a program. Default: none.

```yaml
general:
  startup_commands: ["shell-exec zebar"]
```

### Shutdown commands

Commands to run just before the WM exits. Default: none.

```yaml
general:
  shutdown_commands: ["shell-exec taskkill /IM zebar.exe /F"]
```

### Config reload commands

Commands to run after the config has reloaded. Default: none.

```yaml
general:
  config_reload_commands: ["wm-redraw"]
```

### Toggle workspace on refocus

Focusing the workspace you are already on goes back to the previous one, so `alt+2` twice
switches to workspace 2 and back. Default: `false`.

```yaml
general:
  toggle_workspace_on_refocus: true
```

### Ignore focus steal

When a window on a hidden workspace takes focus by itself (e.g. a browser raising itself as a
link opens), stay where you are and mark that window urgent instead of switching to it. See
[urgency](../dynamic-workspaces-and-urgency.md#window-urgency). Default: `false`.

```yaml
general:
  ignore_focus_steal: true
```

### Focus follows cursor

Focus the window under the cursor as the cursor moves. Default: `false`.

```yaml
general:
  focus_follows_cursor: true
```

### Cursor jump

Move the cursor to what keyboard commands focus.

- `enabled`: default `true`.
- `trigger`: when the cursor moves.
  - `monitor_focus`: only when focus goes to another monitor. Default.
  - `window_focus`: to every window that gets focus.
- `on_workspace_switch`: whether switching workspaces moves it too. Off keeps the cursor where it
  is, e.g. on the status bar button just clicked. Default: `false`.

```yaml
general:
  cursor_jump:
    enabled: true
    trigger: "window_focus"
    on_workspace_switch: false
```

### Grab and move

Hold a key and drag anywhere on a window: left button moves it, right button resizes it from
the nearest edge or corner. Escape cancels. See [Grab and move](../grab-and-move.md).

- `enabled`: default `true`.
- `modifier`: the key to hold, `alt` (default) or `win`.
- `resize`: whether right-drag resizes. Off, right clicks with the key held reach the window as
  usual. Default: `true`.
- `draw`: how a resize draws the windows it changes.
  - `live`: the real windows, each at its new size once its app has caught up. Default.
  - `peeks`: stand-ins kept in step with the layout every frame, while the real windows resize
    behind them. Tiled windows outside stacks only; the rest are drawn live.

```yaml
general:
  grab_and_move:
    enabled: true
    modifier: "alt"
    resize: true
    draw: "live"
```

### Show all in taskbar

Show the windows of every workspace in the taskbar, not only the ones on screen. Default: `false`.

```yaml
general:
  show_all_in_taskbar: true
```

## Gaps

Space around tiled windows. Every gap is a length (`"20px"` or a percentage of the monitor).

```yaml
gaps:
  # ...
```

### Scale with DPI

Scale pixel gaps with each monitor's scaling, so `20px` is 30 pixels at 150%. Default: `true`.

```yaml
gaps:
  scale_with_dpi: true
```

### Inner gap

Space between neighbouring windows. Default: `"20px"`.

```yaml
gaps:
  inner_gap: "20px"
```

### Outer gap

Space between windows and the screen edge, per side. Default: `"20px"` each.

```yaml
gaps:
  outer_gap:
    top: "20px"
    right: "20px"
    bottom: "20px"
    left: "20px"
```

### Single window outer gap

Replaces `outer_gap` while a workspace has a single tiled window, e.g. to keep a lone window
from stretching across an ultrawide monitor. Default: unset.

```yaml
gaps:
  single_window_outer_gap:
    top: "60px"
    right: "400px"
    bottom: "60px"
    left: "400px"
```

### Monitors

Other outer gaps on some monitors, e.g. room for a bar on one of them. Default: none.

- `monitor`: the [monitor](README.md#values): a name, or a number from `0`, left to right.
- `outer_gap`, `single_window_outer_gap`: as above, on this monitor. Left out, they stay as set
  for all monitors.

Each monitor takes the first entry that matches it.

```yaml
gaps:
  monitors:
    - monitor: "DEL40A3"
      outer_gap:
        top: "60px"
        right: "20px"
        bottom: "20px"
        left: "20px"
```

## Window behavior

```yaml
window_behavior:
  # ...
```

### Initial state

State of new windows: `tiling` (default) or `floating`. [Window rules](Window-Rules.md) can
set it per app.

```yaml
window_behavior:
  initial_state: "floating"
```

### Exit fullscreen on new window

Take a fullscreen window out of fullscreen when another window opens on its workspace, so the
new one isn't hidden behind it. Default: `true`.

```yaml
window_behavior:
  exit_fullscreen_on_new_window: false
```

### Drop indicator

Highlight where a dragged window will land, in front of every window: the exact place and size it
gets when dropped there, or the stack it joins. See
[dragging windows](../layouts.md#dragging-windows).

- `enabled`: default `true`.
- `blur`: blur the windows it goes over, like Windows' own snap preview. The window you drag stays
  sharp. Needs Windows 11 with its transparency effects on, and pauses with energy saver. Default:
  `true`.
- `color`: a [color](Colors.md). Default: the focused window's border color.

How it moves is set in [`animations.drop_indicator`](Animations.md#drop-indicator).

```yaml
window_behavior:
  drop_indicator:
    enabled: true
    blur: true
    color: "accent"
```

### State defaults

How windows float and go fullscreen. Also the defaults of `set-floating`, `toggle-floating`,
`set-fullscreen` and `toggle-fullscreen` when given no flags.

#### Floating

- `centered`: place floating windows in the middle of the monitor. Default: `true`.
- `shown_on_top`: keep floating windows above tiled ones. Default: `true`.

```yaml
window_behavior:
  state_defaults:
    floating:
      centered: true
      shown_on_top: true
```

#### Fullscreen

- `maximized`: maximize instead, for windows that have a maximize button. Default: `false`.
- `shown_on_top`: keep fullscreen windows above all others. Default: `false`.

```yaml
window_behavior:
  state_defaults:
    fullscreen:
      maximized: false
      shown_on_top: false
```
