<div align="center">

  <br>
  <img src="./resources/assets/logo.svg" width="140" alt="Gloss logo" />
  <br>

# Gloss

**A keyboard-driven tiling window manager for Windows, with animations, an overview, stacks and a scrolling layout.**

[Install](#install) •
[Docs](#docs) •
[Features](#features) •
[Default keybindings](#default-keybindings)

</div>

> [!NOTE]
> **Based on [GlazeWM](https://github.com/glzr-io/glazewm)** by glzr.io, but not made or supported by
> them. For GlazeWM itself, go to [glzr-io/glazewm](https://github.com/glzr-io/glazewm). Report
> problems with Gloss here.

GlazeWM's commands, IPC and YAML config are kept, so bars made for it, such as
[Zebar](https://github.com/glzr-io/zebar) and [YASB](https://github.com/amnweb/yasb), work with Gloss.
That's also why the program is still called `glazewm.exe`. Windows only, no prebuilt releases.

## Install

Windows 10 or 11, and [Rust](https://rustup.rs/).

```sh
git clone https://github.com/florensm/glazewm
cd glazewm
cargo build --release
.\target\release\glazewm.exe start
```

The default config is written to `%userprofile%\.glzr\glazewm\` on first launch. `alt+shift+r`
reloads it.

## Docs

📖 **[Wiki](https://github.com/florensm/glazewm/wiki)**: every config option, file by file, with
examples. The same pages are in [`docs/config`](docs/config/README.md):

| Page | File |
| --- | --- |
| [General](docs/config/General.md): startup, focus, mouse, gaps, window behaviour | `config.yaml` |
| [Keybindings](docs/config/Keybindings.md): keybindings, binding modes, key names | `keybinds.yaml` |
| [Workspaces](docs/config/Workspaces.md): workspaces, layouts, special workspace | `workspaces.yaml` |
| [Animations](docs/config/Animations.md): every animation, easings, particles | `animations.yaml` |
| [Window effects](docs/config/Window-Effects.md): borders, corners, transparency, blur | `window_effects.yaml` |
| [Window rules](docs/config/Window-Rules.md): per-app rules | `window_rules.yaml` |
| [Stacks](docs/config/Stacks.md): tab bars, auto-stacking | `stack.yaml` |
| [Overview](docs/config/Overview.md): layouts, look, motion, hot corner | `overview.yaml` |
| [Colors](docs/config/Colors.md): hex, Windows accent, palette files | |

## Features

New compared to GlazeWM:

- **Animations** for moves, resizes, opens, closes, fullscreen, minimize and workspace switches,
  with bezier and spring easings. [Config](docs/config/Animations.md)
- **Overview** (`alt+w`): every workspace's windows, live, in layouts you make. Search, drag
  between workspaces, your own keybindings, hot corner, settings you change live (`F2`). [Guide](docs/overview.md) •
  [Config](docs/config/Overview.md)
- **Layouts**: `split`, `dwindle` and `scrolling` (columns on a strip that scrolls sideways),
  per workspace.
  [Guide](docs/layouts.md) • [Config](docs/config/Workspaces.md#scrolling-layout)
- **Stacks**: windows sharing a tile behind a tab bar, and rules that stack apps as they open.
  [Guide](docs/stacks.md) • [Config](docs/config/Stacks.md)
- **Special workspace**: a scratch workspace summoned onto any monitor.
  [Guide](docs/special-workspace.md) • [Config](docs/config/Workspaces.md#special-workspace)
- **Dynamic workspaces** and **window urgency**.
  [Guide](docs/dynamic-workspaces-and-urgency.md) • [Config](docs/config/Workspaces.md#dynamic-workspaces)
- **Grab and move**: hold `alt` and drag anywhere on a window to move it, right-drag to resize.
  [Guide](docs/grab-and-move.md) • [Config](docs/config/General.md#grab-and-move)
- **Window effects**: borders with glow, rounded corners, transparency, blurred backdrops, colors
  from the Windows accent or a palette file. [Config](docs/config/Window-Effects.md)
- **Mouse wheel keybindings**, **split config files** with `include`, and window rules that run
  on focus or title change.

## Default keybindings

<details>
<summary>All default keybindings</summary>

From [`keybinds.yaml`](resources/assets/sample-config/keybinds.yaml).

| Keys | Action |
| --- | --- |
| `alt+h/j/k/l` or arrows | Focus left / down / up / right |
| `alt+shift+h/j/k/l` or arrows | Move window |
| `alt+1` … `alt+9` | Focus workspace |
| `alt+shift+1` … `alt+shift+9` | Move window to workspace and follow it |
| `alt+s` / `alt+a` | Next / previous active workspace |
| `alt+d` | Recent workspace |
| `alt+n` / `alt+shift+n` | Focus / move window to an empty workspace |
| `alt+wheel_down` / `alt+wheel_up` | Next / previous workspace (add `ctrl` to take the window along) |
| `alt+shift+a/f/d/s` | Move workspace to the monitor left / right / up / down |
| `alt+w` | Toggle overview |
| `alt+oem_minus` / `alt+shift+oem_minus` | Focus / move window to special workspace |
| `alt+shift+u` | Focus the urgent window |
| `alt+g` | Stack or unstack the focused window |
| `alt+shift+g` | Stack mode (absorb neighbours with `h/j/k/l`) |
| `alt+.` / `alt+,` | Next / previous tab in a stack |
| `alt+[` / `alt+]` | Scrolling: take window into the column left / right, or out of its own |
| `alt+c` / `alt+shift+c` | Scrolling: cycle column width / window height |
| `alt+z` / `alt+shift+z` | Scrolling: maximize column / fill available width |
| `alt+x` / `alt+shift+x` | Scrolling: center column / center visible columns |
| `alt+b` | Scrolling: tabbed column on or off |
| `alt+home` / `alt+end` | Scrolling: first / last column (add `shift` to move) |
| `alt+u` / `alt+p` / `alt+i` / `alt+shift+o` | Resize width − / + and height − / + |
| `alt+r` | Resize mode |
| `alt+v` | Toggle tiling direction |
| `alt+shift+space` / `alt+t` | Toggle floating / tiling |
| `alt+f` / `alt+m` | Toggle fullscreen / minimized |
| `alt+space` | Cycle focus between tiling and floating windows |
| `alt+enter` | Open `cmd` |
| `alt+shift+q` | Close window |
| `alt+shift+r` / `alt+shift+w` | Reload config / redraw |
| `alt+shift+p` | Pause the WM and all other keybindings |
| `alt+shift+e` | Exit |
| `alt` + left / right drag | Move / resize a window ([grab and move](docs/config/General.md#grab-and-move)) |

</details>

## License

GPL-3.0, as GlazeWM, which Gloss is based on. See [LICENSE](LICENSE.md). [Contributing](CONTRIBUTING.md).
