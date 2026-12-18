# Special workspace

The full reference, for working on the WM: every behaviour, edge case and how it's built.
To use the feature, read the [short guide](../special-workspace.md).

A scratch workspace for parking windows you want close at hand but out of
the way. There is one special workspace, shared by all monitors. Summoning
it pulls it onto the focused monitor, and leaving it takes you back to the
workspace you were on.

It works like any other workspace (tiling, stacks, floating windows,
layouts), with these differences:

- It is configured in its own `special_workspace` section, not in
  `workspaces`.
- Workspace cycling (`--next-active-workspace`, `--prev-workspace`,
  `--next-active-workspace-on-monitor`, `--next-empty-workspace` and so on)
  skips it. Cycling from inside it goes to the first workspace (next) or
  the last one (previous).
- It is never remembered as the recent workspace, so
  `focus --recent-workspace` and `toggle_workspace_on_refocus` work as if
  it weren't there.
- It always sorts after every other workspace.
- Like a dynamic workspace, it is removed once it is empty and you
  leave it.
- `update-workspace-config` can't change it. Edit the config instead.

## Config

Options: [special workspace](../config/Workspaces.md#special-workspace).

A config with an invalid name fails to load (or to reload).

## Commands

| Command | Behaviour |
| --- | --- |
| `focus --special-workspace` (`alt+-` in the sample config) | If the special workspace isn't focused, move it to the focused monitor (creating it if needed) and focus it. If it is focused, go back to the workspace this monitor showed most recently before it, or else to the recent workspace. |
| `move --special-workspace` (`alt+shift+-` in the sample config) | Move the focused window to the special workspace, keeping focus where it is. If the window is already in it, move the window back to the workspace `focus --special-workspace` would return to. |

Moving a window to an inactive special workspace creates it on the focused
monitor. If it is already active on another monitor, the window goes there
and the special workspace stays put until you summon it.

With the `slide` workspace-switch style, the special workspace slides up
from below the others when summoned and back down when you leave it,
whatever the configured `direction`. `animations.special_workspace` gives
it a switch of its own, e.g. a quick drift while other workspaces slide
(see [Animations](../config/Animations.md#special-workspace)).

## Window rules

To open an app on the special workspace, use `move --workspace <name>` in
a window rule. Unlike `move --special-workspace`, it doesn't toggle, so it
leaves a window that is already there in place:

```yaml
window_rules:
  - commands: ["move --workspace special"]
    match:
      - window_process: { equals: "Spotify" }
```

## IPC

Workspaces carry an `isSpecial` flag in query responses and events.

## Overview

The overview shows the special workspace on every monitor, set apart from
the other workspaces. See [Overview](./overview.md).
