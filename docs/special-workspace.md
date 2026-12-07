# Special workspace

A scratch workspace for windows you want close at hand but out of the way. There is one, shared by
all monitors: summon it onto the focused monitor, and leave it to go back to where you were.

| Command | Key | Does |
| --- | --- | --- |
| `focus --special-workspace` | `alt+-` | Summon it to the focused monitor, or leave it if it's focused. |
| `move --special-workspace` | `alt+shift+-` | Send the window there, keeping focus where it is. From inside it, send the window back. |

```yaml
special_workspace:
  name: "special"
  display_name: "Scratch"
  layout: "scrolling"
```

Options: [special workspace](config/Workspaces.md#special-workspace).

It works like any other workspace (tiling, stacks, floating, layouts), except:

- Workspace cycling (`--next-workspace`, `--next-empty-workspace`, ...) skips it.
- It's never the recent workspace, so `focus --recent-workspace` and `toggle_workspace_on_refocus`
  ignore it.
- It's removed once it's empty and you leave it.
- With the `slide` switch style, it slides up from below.

## Open an app on it

`move --workspace <name>` in a window rule. Unlike `move --special-workspace`, it doesn't toggle:

```yaml
window_rules:
  - commands: ["move --workspace special"]
    match:
      - window_process: { equals: "Spotify" }
```

## IPC

Workspaces carry an `isSpecial` flag in queries and events.

---

Every detail, and how it's built: [full reference](internals/special-workspace.md).
