# Dynamic workspaces & window urgency

Two separate features with one idea: the WM tells you what happened, rather than rearranging your
screen on its own.

## Dynamic workspaces

Workspaces made on demand beyond the ones in `workspaces`, and removed once empty. On in the
default config.

```yaml
general:
  dynamic_workspaces: true
```

| Command | Key | Does |
| --- | --- | --- |
| `focus --next-empty-workspace` | `alt+n` | Focus the first workspace with no windows. |
| `move --next-empty-workspace` | `alt+shift+n` | Move the window there, without following it. |

They look for, in order: an empty workspace on this monitor, an unused one from the config, an
empty one on another monitor, and only then a new dynamic one.

- A new workspace is named with the lowest unused number: with `1` to `9` configured, the first
  dynamic one is `10`.
- `focus --workspace <name>` with a name that isn't configured makes that workspace.
- `--next-workspace` and `--prev-workspace` go through dynamic workspaces too, after the
  configured ones.
- A config reload leaves dynamic workspaces alone.

## Window urgency

A window is *urgent* from the moment it asks for attention until it's focused. The WM only flags
it; what happens next is up to you or your status bar.

A window becomes urgent when:

- its taskbar button flashes, e.g. a chat app with a new message;
- it takes the foreground from the background, e.g. a browser opening a link, and
  [`ignore_focus_steal`](config/General.md#ignore-focus-steal) is on. The WM then stays where
  you are rather than switching to it.

Its taskbar button stops flashing once it's flagged. A focused window is never urgent.

| Command | Key | Does |
| --- | --- | --- |
| `focus --urgent-window` | `alt+shift+u` | Focus the window that most recently asked for attention, switching workspace if needed. |
| `set-urgency` | | Flag the window. `set-urgency --urgent=false` clears it. |

### Look

Give urgent windows their own border with
[`urgent_window`](config/Window-Effects.md#window-states). Unset, they look like any other.

```yaml
window_effects:
  urgent_window:
    border:
      enabled: true
      color: "#f5a524"
```

### Apps the WM can't see

A window rule can turn a title change into urgency:

```yaml
window_rules:
  - commands: ["set-urgency"]
    on: ["title_change"]
    match:
      - window_process: { equals: "Discord" }
        window_title: { regex: '^\(\d+\)' }
```

### Status bars

Windows carry `isUrgent` in `query windows` and `query workspaces`. The `window_urgency_changed`
event fires when a window becomes urgent and when it's cleared:

```sh
glazewm sub --events window_urgency_changed
```

```jsonc
{
  "eventType": "window_urgency_changed",
  "updatedWindow": { "type": "window", "isUrgent": true, ... },
  "workspaceName": "1"
}
```

To show urgent workspaces in a bar:

1. Seed a set at startup from `query workspaces`, with the workspaces that have an `isUrgent`
   window.
2. On `window_urgency_changed`, add or remove `workspaceName` by `updatedWindow.isUrgent`.
3. On `window_unmanaged`, drop the window: one closed while urgent sends no clearing event.

Use `workspaceName` rather than the window's `parentId`, which is a split container when the
window is nested.

---

Every detail, and how it's built: [full reference](internals/dynamic-workspaces-and-urgency.md).
