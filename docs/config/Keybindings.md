# Keybindings

Options in `keybinds.yaml`: `keybindings` and `binding_modes`.

## Keybindings

A list. Each entry runs its `commands` when any of its `bindings` is pressed.

```yaml
keybindings:
  - commands: ["focus --workspace 1"]
    bindings: ["alt+1"]
```

### Bindings

Key combinations, keys joined with `+`, e.g. `alt+shift+h`. Several bindings can run the same
commands. Key names are in the [key list](#key-list).

```yaml
keybindings:
  - commands: ["focus --direction left"]
    bindings: ["alt+h", "alt+left"]
```

Prefer `alt` over the Windows key: Windows keeps many `win` shortcuts (e.g. `lwin+l`) for itself.

### Commands

Commands run in order. See [Commands](#commands-to-bind) for what can be bound.

```yaml
keybindings:
  # Send the window to workspace 1 and follow it.
  - commands: ["move --workspace 1", "focus --workspace 1"]
    bindings: ["alt+shift+1"]
```

### Cooldown

`cooldown_ms`: after the binding triggers, ignore it for this many milliseconds. Makes one flick
of the mouse wheel one step instead of several. Default: none.

```yaml
keybindings:
  - commands: ["focus --next-workspace"]
    bindings: ["alt+wheel_down"]
    cooldown_ms: 150
```

### Mouse wheel

`wheel_up`, `wheel_down`, `wheel_left` and `wheel_right` work as keys, but only as the last key of
a binding. While the other keys of a wheel binding are held, the wheel doesn't scroll the window
under the cursor.

```yaml
keybindings:
  # Scroll along a scrolling layout's columns.
  - commands: ["focus --direction right"]
    bindings: ["alt+wheel_right", "alt+shift+wheel_down"]
  - commands: ["focus --direction left"]
    bindings: ["alt+wheel_left", "alt+shift+wheel_up"]
```

## Binding modes

A binding mode swaps in its own keybindings while it is on, e.g. a resize mode where `h` and `l`
resize until `escape`. Turn one on with `wm-enable-binding-mode --name <name>` and off with
`wm-disable-binding-mode --name <name>`.

- `name`: used by the two commands above.
- `display_name`: shown by status bars instead of `name`. Optional.
- `keybindings`: as above.

```yaml
binding_modes:
  - name: "resize"
    display_name: "Resize"
    keybindings:
      - commands: ["resize --width -2%"]
        bindings: ["h", "left"]
      - commands: ["resize --width +2%"]
        bindings: ["l", "right"]
      - commands: ["wm-disable-binding-mode --name resize"]
        bindings: ["escape", "enter"]

keybindings:
  - commands: ["wm-enable-binding-mode --name resize"]
    bindings: ["alt+r"]
```

## Commands to bind

The default `keybinds.yaml` binds most of these. Arguments in `<>`.

| Command | Does |
| --- | --- |
| `focus --direction <left\|right\|up\|down>` | Focus the window that way. |
| `focus --workspace <name>` | Go to a workspace. |
| `focus --next-workspace`, `--prev-workspace` | Next or previous workspace. |
| `focus --next-active-workspace`, `--prev-active-workspace` | Next or previous workspace that is in use. |
| `focus --recent-workspace` | The workspace you were on before. |
| `focus --next-empty-workspace` | An empty workspace, made if needed with dynamic workspaces. |
| `focus --special-workspace` | Summon the special workspace, or go back. |
| `focus --urgent-window` | The window that last asked for attention. |
| `focus --monitor <monitor>` | A [monitor](README.md#values): a name, or a number, 0 being the leftmost. |
| `move --direction <dir>` | Move the window that way. |
| `move --workspace <name>` | Send the window to a workspace. Also takes the other `focus` workspace flags. |
| `move-workspace --direction <dir>` | Move the workspace to the monitor that way. |
| `resize --width <length>`, `--height <length>` | Grow or shrink by an amount, e.g. `+2%` or `-20px`. |
| `size --width <length>`, `--height <length>` | Set a size. |
| `toggle-floating`, `toggle-tiling`, `toggle-fullscreen`, `toggle-minimized` | Change the window's state. |
| `set-floating`, `set-tiling`, `set-fullscreen`, `set-minimized` | The same, one way only. |
| `toggle-tiling-direction` | Where the next split goes, in `split` layouts. |
| `set-layout <split\|dwindle\|scrolling>` | The focused workspace's layout. |
| `toggle-overview` | Open or close the [overview](Overview.md). `--preset <name>` opens one of its [presets](Overview.md#presets). |
| `close` | Close the window. |
| `shell-exec <program>` | Run a program, e.g. `shell-exec wt`. |
| `wm-cycle-focus` | Go between tiled, floating and fullscreen windows. |
| `wm-enable-binding-mode --name <name>`, `wm-disable-binding-mode --name <name>` | Binding modes. |
| `wm-toggle-pause` | Pause all other keybindings until pressed again. |
| `wm-reload-config`, `wm-redraw`, `wm-exit` | Reload the config, redraw every window, exit. |

Stack commands are in [Stacks](../stacks.md#commands), scrolling layout commands in
[Layouts](../layouts.md#scrolling).

## Key list

| Key                   | Description                                                               |
| --------------------- | ------------------------------------------------------------------------- |
| `a` - `z`             | Alphabetical letter keys                                                  |
| `0` - `9`             | Number keys                                                               |
| `numpad0` - `numpad9` | Numerical keypad keys                                                     |
| `f1` - `f24`          | Function keys                                                             |
| `shift`               | Either left or right SHIFT key                                            |
| `lshift`              | The left SHIFT key                                                        |
| `rshift`              | The right SHIFT key                                                       |
| `control`             | Either left or right CTRL key                                             |
| `lctrl`               | The left CTRL key                                                         |
| `rctrl`               | The right CTRL key                                                        |
| `alt`                 | Either left or right ALT key                                              |
| `lalt`                | The left ALT key                                                          |
| `ralt`                | The right ALT key                                                         |
| `lwin`                | The left ⊞ Windows logo key                                               |
| `rwin`                | The right ⊞ Windows logo key                                              |
| `space`               | The spacebar key                                                          |
| `escape`              | The ESCAPE key                                                            |
| `back`                | The BACKSPACE key                                                         |
| `tab`                 | The TAB key                                                               |
| `enter`               | The ENTER key                                                             |
| `left`                | The ← arrow key                                                           |
| `right`               | The → arrow key                                                           |
| `up`                  | The ↑ arrow key                                                           |
| `down`                | The ↓ arrow key                                                           |
| `num_lock`            | The NUM LOCK key                                                          |
| `scroll_lock`         | The SCROLL LOCK key                                                       |
| `caps_lock`           | The CAPS LOCK key                                                         |
| `page_up`             | The PAGE UP key                                                           |
| `page_down`           | The PAGE DOWN key                                                         |
| `insert`              | The INSERT key                                                            |
| `delete`              | The DELETE key                                                            |
| `end`                 | The END key                                                               |
| `home`                | The HOME key                                                              |
| `print_screen`        | The PRINT SCREEN key                                                      |
| `multiply`            | The `*` key (only on numpad)                                              |
| `add`                 | The `+` key (only on numpad)                                              |
| `subtract`            | The `-` key (only on numpad)                                              |
| `decimal`             | The DEL key (only on numpad)                                              |
| `divide`              | The `/` key (only on numpad)                                              |
| `volume_up`           | The volume up key                                                         |
| `volume_down`         | The volume down key                                                       |
| `volume_mute`         | The volume mute key                                                       |
| `media_next_track`    | The media next track key                                                  |
| `media_prev_track`    | The media prev track key                                                  |
| `media_stop`          | The media stop key                                                        |
| `media_play_pause`    | The media play/pause key                                                  |
| `oem_semicolon`       | The `;`/`:` key on a US standard keyboard (varies by keyboard)            |
| `oem_question`        | The `/`/`?` key on a US standard keyboard (varies by keyboard)            |
| `oem_tilde`           | The `` ` ``/`~` key on a US standard keyboard (varies by keyboard)        |
| `oem_open_brackets`   | The `[`/`{` key on a US standard keyboard (varies by keyboard)            |
| `oem_pipe`            | The `\`/`\|` key on a US standard keyboard (varies by keyboard)           |
| `oem_close_brackets`  | The `]`/`}` key on a US standard keyboard (varies by keyboard)            |
| `oem_quotes`          | The `'`/`"` key on a US standard keyboard (varies by keyboard)            |
| `oem_8`               | The `` ` ``/`¬` key on a UK keyboard (varies by keyboard)                 |
| `oem_102`             | The `\`/`\|` key next to left Shift on ISO keyboards (varies by keyboard) |
| `oem_plus`            | The `=`/`+` key on a US standard keyboard (varies by keyboard)            |
| `oem_comma`           | The `,`/`<` key on a US standard keyboard (varies by keyboard)            |
| `oem_minus`           | The `-`/`_` key on a US standard keyboard (varies by keyboard)            |
| `oem_period`          | The `.`/`>` key on a US standard keyboard (varies by keyboard)            |
| `muhenkan`            | The 無変換 (non-convert) key for Japanese keyboard layouts                |
| `henkan`              | The 変換 (convert) key for Japanese keyboard layouts                      |
| `wheel_up`            | Turning the mouse wheel up, once per notch                                |
| `wheel_down`          | Turning the mouse wheel down, once per notch                              |
| `wheel_left`          | Turning a horizontal mouse wheel left, or tilting it                      |
| `wheel_right`         | Turning a horizontal mouse wheel right, or tilting it                     |

A key that isn't listed usually still works by its character, e.g. `alt+å`.

> German and US-international layouts treat the right `alt` key differently. For them, use
> `ralt+ctrl` instead of `ralt`.
