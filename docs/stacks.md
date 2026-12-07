# Stacks

Several windows in one tile, one shown at a time, with a tab bar to switch between them. Options
are in [`stack.yaml`](config/Stacks.md).

## Commands

| Command | Key | Does |
| --- | --- | --- |
| `toggle-stack` | `alt+g` | Wrap the window in a new stack, or take it out of its stack. |
| `stack-absorb-neighbor --direction <dir>` | `alt+shift+g`, then `h/j/k/l` | Pull the neighbour that way into the stack. A neighbouring stack is merged in. |
| `cycle-stack-focus [--prev]` | `alt+.` / `alt+,` | Next / previous tab. |
| `float-out-of-stack` | | Take the window out of its stack, floating. |
| `focus-stack-index --index <n>` | | Focus tab `n`, counting from 0. |
| `move-stack-tab [--prev]` | | Move the tab one place right (or left). |
| `move-to-stack --name <name>` | | Move the window into the named stack, on any workspace. Creates it if needed. |
| `stack-all` | | Stack every tiling window of the workspace. |
| `unstack-all` | | Take apart every stack on the workspace. |

`alt+shift+g` enters the `stack` [binding mode](config/Keybindings.md#binding-modes); `escape`
leaves it.

## Tab bar

- Click a tab to show it, or turn the wheel over the bar.
- Middle-click a tab, or click its close button, to close its window.
- Drag tabs sideways to reorder them.
- Right-click a tab for Close, Float window and Remove from stack.
- Drop a window onto a bar to add it to that stack. A stacked window brings its whole stack.
- Hover a cut-off tab for its full title.
- A tab whose window asks for attention is highlighted until it's shown.

## A stack acts as one window

- Moving, resizing, floating, fullscreen and minimizing apply to the whole stack. Fullscreen hides
  the tab bar; `cycle-stack-focus` still switches tabs.
- Directional focus enters a stack through its shown tab.
- Closing a tab never changes the stack's size.
- An unnamed stack goes away when one window is left. A named stack stays until it's empty, so
  windows that open later can still join it.
- A window floated out of a tiling stack goes back in with `toggle-floating`.

## Auto-stacking

Put windows into a named stack as they open:

```yaml
stack:
  auto_stack:
    - name: "browsers"
      match:
        - window_process: { regex: "firefox|chrome|msedge" }
```

- There is one stack per name, across all workspaces. A matching window joins it wherever it
  opens, as its shown tab. It only takes focus if you opened it yourself.
- Dialogs, tool windows and owned windows never join (`allow_owned` lets owned ones in).
- A window you take out of its stack is never pulled back in.
- Window rules that would move a stacked window or change its state are skipped.
- A window that matches but isn't stacked is logged with the reason.

All options: [auto stack](config/Stacks.md#auto-stack).

## Staying usable while a popup is open

Some apps (often WPF) disable all their windows while a dialog is open, the stacked ones included.
The `stay-interactive` window rule command keeps an app's stacked windows usable meanwhile, and
keeps the dialog floating on top:

```yaml
window_rules:
  - commands: ["stay-interactive"]
    match:
      - window_process: { equals: "MyApp" }
```

The app doesn't expect input elsewhere while its dialog is open, so only turn this on for apps
you've checked.

---

Every detail, and how it's built: [full reference](internals/stacks.md).
