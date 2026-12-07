# Window rules

Options in `window_rules.yaml`. A rule runs commands on the windows it matches, e.g. to send an
app to a workspace or start it floating.

```yaml
window_rules:
  - commands: ["move --workspace 3"]
    match:
      - window_process: { equals: "Discord" }
```

## Commands

Commands to run on each matching window, in order. Any command that acts on a window works,
plus a few meant for rules (see [Rule commands](#rule-commands)).

```yaml
window_rules:
  - commands: ["set-floating --centered --width 1200px --height 800px"]
    match:
      - window_process: { equals: "KeePassXC" }
```

## Match

A list of conditions. The rule applies when **any** entry matches. Within one entry, **all** of
its keys must match.

- `window_process`: the program's name, without `.exe` (e.g. `msedge`).
- `window_class`: the window's class name.
- `window_title`: the window's title.

```yaml
window_rules:
  - commands: ["ignore"]
    match:
      # Zebar, by process.
      - window_process: { equals: "zebar" }
      # Picture-in-picture: title and class must both match.
      - window_title: { regex: "[Pp]icture.in.[Pp]icture" }
        window_class: { regex: "Chrome_WidgetWin_1|MozillaDialogClass" }
```

`glazewm query windows` lists open windows with their process, class and title.

### Match types

Each key takes one of:

- `equals`: exactly this text.
- `includes`: contains this text.
- `regex`: matches this [regular expression](https://docs.rs/regex/latest/regex/#syntax).
- `not_equals`: anything but this text.
- `not_regex`: doesn't match this regular expression.

All are case-sensitive; start a regex with `(?i)` to ignore case. Write a regex in single quotes,
so backslashes stay as they are.

```yaml
window_rules:
  - commands: ["move --workspace 2"]
    match:
      - window_title: { regex: '(?i)\bspotify\b' }
```

## On

When the rule runs:

- `manage`: when the WM starts managing the window, as it opens.
- `focus`: whenever the window gets focus.
- `title_change`: whenever the window's title changes.

Default: `["manage", "title_change"]`.

```yaml
window_rules:
  - commands: ["set-transparency --opacity 90%"]
    on: ["focus"]
    run_once: false
    match:
      - window_process: { equals: "WindowsTerminal" }
```

## Run once

Run the rule only the first time it matches each window. Turn it off for rules that should run on
every focus or title change. Default: `true`.

```yaml
window_rules:
  # Mark Discord urgent whenever its title shows an unread count.
  - commands: ["set-urgency"]
    on: ["title_change"]
    run_once: false
    match:
      - window_process: { equals: "Discord" }
        window_title: { regex: '^\(\d+\)' }
```

## Rule commands

Commands that are mostly useful in rules:

| Command | Does |
| --- | --- |
| `ignore` | Leave the window unmanaged: never tiled, moved or given effects. |
| `force-manage` | Manage a window the WM would skip, such as a tool window. |
| `set-floating [--centered] [--width <length>] [--height <length>]` | Start floating, optionally centered at a size. |
| `set-fullscreen`, `set-minimized`, `set-tiling` | Start in that state. |
| `move --workspace <name>` | Open on a workspace, e.g. `move --workspace special`. |
| `move-to-stack --name <name>` | Join a named stack (or see [auto-stacking](Stacks.md#auto-stack)). |
| `set-transparency --opacity <opacity>` | See-through, e.g. `90%`. |
| `set-title-bar-visibility <shown\|hidden>` | Show or hide the title bar. |
| `set-urgency` | Flag the window as asking for attention. |
| `stay-interactive` | Keep an app's stacked windows usable while it shows a blocking popup. |

For the special workspace, use `move --workspace special`, not `move --special-workspace`, which
toggles and so would move a window back out.

## Examples

```yaml
window_rules:
  # Chat apps on workspace 3.
  - commands: ["move --workspace 3"]
    match:
      - window_process: { regex: "Discord|Slack|Teams" }

  # Music on the special workspace.
  - commands: ["move --workspace special"]
    match:
      - window_process: { equals: "Spotify" }

  # Video player fullscreen.
  - commands: ["set-fullscreen"]
    match:
      - window_process: { equals: "mpv" }

  # Standard dialogs and property sheets float.
  - commands: ["set-floating --centered"]
    match:
      - window_class: { equals: "#32770" }
      - window_title: { includes: "Properties" }

  # No title bars, except for Explorer.
  - commands: ["set-title-bar-visibility hidden"]
    match:
      - window_process: { not_equals: "explorer" }

  # A launcher that is a tool window.
  - commands: ["force-manage"]
    match:
      - window_process: { equals: "Flow.Launcher" }
        window_title: { equals: "Flow.Launcher" }
```
