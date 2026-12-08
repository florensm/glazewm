# Stacks

Options in `stack.yaml`: the tab bar of stacks, where new windows go, and auto-stacking. See
[Stacks](../stacks.md) for how stacks behave and their commands.

```yaml
stack:
  # ...
```

## Tab bar

### Tab bar height

As a length. `"0px"` hides the tab bar. Default: `"28px"`.

```yaml
stack:
  tab_bar_height: "28px"
```

### Tab bar position

`top` (default) or `bottom`.

```yaml
stack:
  tab_bar_position: "bottom"
```

### Tab colors

Each is a [color](Colors.md): hex, `"accent"`, or a palette file.

- `tab_bar_background`: the strip behind the tabs. Always opaque. Default: `"#1f1f1f"`.
- `tab_active_background`: the active tab. Default: `"#3a3a3a"`.
- `tab_hover_background`: a hovered tab. Default: `"#2c2c2c"`.
- `tab_urgent_background`: a tab whose window asks for attention. Default: `"#8a5a00"`.
- `tab_inactive_background`: other tabs. Transparent shows the strip. Default: `"#00000000"`.
- `tab_text_color`: the active tab's title. Default: `"#ffffff"`.
- `tab_inactive_text_color`: other tabs' titles. Default: `"#a0a0a0"`.

```yaml
stack:
  tab_bar_background: "#1e1e2e"
  tab_active_background: "accent"
  tab_hover_background: "#313244"
  tab_urgent_background: "#f9e2af"
  tab_inactive_background: "#00000000"
  tab_text_color: "#11111b"
  tab_inactive_text_color: "#a6adc8"
```

### Tab font family

Font of tab titles. Falls back to Segoe UI where it isn't installed (Windows 10). Default:
`"Segoe UI Variable Text"`.

```yaml
stack:
  tab_font_family: "JetBrains Mono"
```

### Tab font size

As a length. Default: `"12px"`.

```yaml
stack:
  tab_font_size: "12px"
```

### Tab corner radius

Rounding of the tabs and the strip, as a length. Inside a window border, the strip follows the
border's corners instead. Default: `"8px"`.

```yaml
stack:
  tab_corner_radius: "0px"
```

### Tab min width

Narrowest a tab gets before the bar scrolls, as a length. Below about `60px`, tabs show only their
icon. Default: `"48px"`.

```yaml
stack:
  tab_min_width: "120px"
```

### Tab max width

Widest a tab gets, as a length. `"0px"` lets tabs share the whole bar. Default: `"0px"`.

```yaml
stack:
  tab_max_width: "240px"
```

### Show tab icons

Show each window's icon on its tab. Default: `true`.

```yaml
stack:
  show_tab_icons: false
```

### Show tab numbers

Put each tab's position before its title ("1. Title"), e.g. to go with
`focus-stack-index --index <n>`. Default: `false`.

```yaml
stack:
  show_tab_numbers: true
```

### Tab close button

- `hover`: on the active and the hovered tab. Default.
- `always`: on every tab.
- `never`: close tabs with a middle click or the right-click menu.

```yaml
stack:
  tab_close_button: "always"
```

### Tab title overrides

Regex replacements on the titles shown on tabs, applied in order. `replace` can use capture groups
as `$1`. Default: none.

```yaml
stack:
  tab_title_overrides:
    # "Page - Mozilla Firefox" shows as "Page".
    - regex: ' - Mozilla Firefox$'
      replace: ""
    # "file.rs - project - Visual Studio Code" shows as "project: file.rs".
    - regex: '^(.+) - (.+) - Visual Studio Code$'
      replace: "$2: $1"
```

## New windows

### New windows join focused stack

A window opened while a stacked window has focus joins that stack, rather than tiling next to
it. Default: `false`.

```yaml
stack:
  new_windows_join_focused_stack: true
```

### New tab position

Where a window joining a stack goes among its tabs: `end` (default) or `after_active`.

```yaml
stack:
  new_tab_position: "after_active"
```

### Float owned popups

Popups of an app that has windows in a stack open floating, rather than tiled. Default: `true`.

```yaml
stack:
  float_owned_popups: true
```

## Auto stack

Rules that put matching windows into a named stack as they open. There is one stack per name,
across all workspaces; a matching window joins it wherever it opens. Default: none.

```yaml
stack:
  auto_stack:
    - name: "browsers"
      match:
        - window_process: { regex: "firefox|chrome|msedge" }
      exclude:
        - window_title: { includes: "Picture-in-Picture" }
      workspace: "2"
```

Dialogs, tool windows and, unless `allow_owned` is set, owned windows never join. A window you
take out of its stack is never pulled back in.

### Name

The stack's name, also usable with `move-to-stack --name <name>`.

### Match

Windows that join, written as in [window rules](Window-Rules.md#match): any entry can match;
within an entry, all keys must.

### Exclude

Windows that never join, even if they match. Same form as `match`. Default: none.

```yaml
stack:
  auto_stack:
    - name: "terminals"
      match:
        - window_process: { equals: "WindowsTerminal" }
      exclude:
        - window_title: { includes: "Administrator" }
```

### Workspace

Where to make the stack if it doesn't exist yet. Default: wherever the window would open.

### Allow owned

Let windows that have an owner window join. These are usually dialogs. Default: `false`.

### Send keys on join

Keys pressed once in each window after it joins, written like [bindings](Keybindings.md#bindings),
e.g. to open a new tab in it. Only for windows opened while the WM runs. Default: none.

```yaml
stack:
  auto_stack:
    - name: "notes"
      match:
        - window_process: { equals: "Obsidian" }
      send_keys_on_join: ["ctrl+p"]
```

### Duplicates

- `keep`: keep tabs with the same title as the joining window. Default.
- `close_older`: close them, as if their close button was clicked.

```yaml
stack:
  auto_stack:
    - name: "docs"
      match:
        - window_process: { equals: "AcroRd32" }
      duplicates: "close_older"
```

### Join untitled

Some apps show a window before giving it a title. A matching window with no title yet is held
back until it gets one; with `join_untitled`, a window at least this big joins right away instead
(lengths; `%` is of its monitor). If the title it gets doesn't match, it leaves again.

```yaml
stack:
  auto_stack:
    - name: "browsers"
      match:
        - window_process: { equals: "firefox" }
      join_untitled:
        min_width: "800px"
        min_height: "500px"
```

## Auto stack title timeout

How long, in milliseconds, a matching window without a title is held back before it is placed
normally. Default: `1500`.

```yaml
stack:
  auto_stack_title_timeout_ms: 1500
```
