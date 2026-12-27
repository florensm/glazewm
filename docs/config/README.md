# Config

Docs for [florensm/glazewm](https://github.com/florensm/glazewm), a fork of
[GlazeWM](https://github.com/glzr-io/glazewm). Every config option, file by file, with examples.

The config is YAML. On first launch the default config is written to
`%userprofile%\.glzr\glazewm\`, split over several files. Each page here goes through one file,
option by option.

| Page | File | Holds |
| --- | --- | --- |
| [General](General.md) | `config.yaml` | Startup commands, focus, mouse, gaps, window behaviour |
| [Keybindings](Keybindings.md) | `keybinds.yaml` | Keybindings, binding modes, key names |
| [Workspaces](Workspaces.md) | `workspaces.yaml` | Workspaces, layouts, scrolling layout, special workspace |
| [Animations](Animations.md) | `animations.yaml` | Every animation, easings, particles |
| [Window effects](Window-Effects.md) | `window_effects.yaml` | Borders, glow, corners, transparency, blur |
| [Window rules](Window-Rules.md) | `window_rules.yaml` | Per-app rules |
| [Stacks](Stacks.md) | `stack.yaml` | Tab bars, auto-stacking |
| [Overview](Overview.md) | `overview.yaml` | The overview |
| [Colors](Colors.md) | | Hex, accent and palette-file colors |

`wm-reload-config` (`alt+shift+r`) applies changes without a restart.

## Config location

To use a config elsewhere, start the WM with `--config`, or set `GLAZEWM_CONFIG_PATH`.

```sh
glazewm.exe start --config="C:\path\to\config.yaml"
```

## Include

`config.yaml` lists the other files under `include`. Paths are relative to `config.yaml`.

```yaml
include:
  - "animations.yaml"
  - "keybinds.yaml"
  - "my-extras.yaml"
```

Any file can hold any section, and a section can be split over files:

```yaml
# my-extras.yaml
general:
  focus_follows_cursor: true

window_rules:
  - commands: ["move --workspace 3"]
    match:
      - window_process: { equals: "Discord" }
```

- A setting may only be set in one file. Setting it twice (e.g. `general.focus_follows_cursor`,
  or the whole `window_rules` list) fails to load and names both files.
- Only `config.yaml` can include others.
- A config without `include` is read on its own.

## Values

**Lengths** are pixels or a percentage, in quotes: `"20px"` or `"5%"`. Percentages are of the
monitor, unless an option says otherwise.

**Opacities** are a percentage or a fraction: `"90%"` or `0.9`.

**Colors**: see [Colors](Colors.md).

**Monitors** are a number or a name:

- `0`, `1`, ...: numbered left to right, so the numbers shift as monitors are connected or
  rearranged.
- `"DEL40A3"`: the hardware ID, which a monitor keeps on any port. Two of one model share it.
- `"DISPLAY1"`: the device name. Windows may hand these out anew.
- `"\\\\?\\DISPLAY#DEL40A3#5&1234abcd&0&UID256#{e6f07b5f-...}"`: the device path, which tells two of
  one model apart.

`glazewm query monitors` lists them as `hardwareId`, `deviceName` and `devicePath`; copy them with
their quotes. Upper and lower case are the same.

**Durations** are in milliseconds, e.g. `duration_ms: 150`.

**Easings**: see [Animations](Animations.md#easing).

## Defaults

Each option lists its value in the default config. An option left out of your config entirely
falls back to a built-in value, which for some options differs, so keep the options you rely on.

## Feature guides

How the features behave, beyond their options: [Layouts](../layouts.md),
[Overview](../overview.md), [Stacks](../stacks.md),
[Special workspace](../special-workspace.md),
[Dynamic workspaces & urgency](../dynamic-workspaces-and-urgency.md),
[Grab and move](../grab-and-move.md).
