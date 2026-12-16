# Stacks

The full reference, for working on the WM: every behaviour, edge case and how it's built.
To use the feature, read the [short guide](../stacks.md).

A stack shows several windows in one tile, one at a time, with a tab bar to
switch between them. The windows stay normal top-level windows managed by
GlazeWM: only the active tab is shown, the other tabs are cloaked.

## Commands

These cover everyday use and are bound in the sample config:

| Command | Behaviour |
| --- | --- |
| `toggle-stack` | Wrap the focused window in a new stack, or take it out of its stack. A floating window gets a floating stack. |
| `stack-absorb-neighbor --direction <dir>` | Pull the neighbouring window in `<dir>` into the focused window's stack. A neighbouring stack is merged in. |
| `cycle-stack-focus [--prev]` | Focus the next (or previous) tab, wrapping around. |
| `float-out-of-stack` | Take the focused window out of its stack as a floating window. |

With the mouse, the tab bar does the same: click a tab, drop a window onto
a bar, drag tabs to reorder them, and right-click a tab to float its window
out.

These are available for your own bindings or scripts:

| Command | Behaviour |
| --- | --- |
| `focus-stack-index --index <n>` | Focus the tab at zero-based index `n`. |
| `move-stack-tab [--prev]` | Move the active tab one position right (or left), wrapping around. |
| `move-to-stack --name <name>` | Move the focused window into the named stack, on any workspace. Creates the stack in place if it doesn't exist. |
| `stack-all` | Put all tiling windows of the workspace into one stack (the focused window's). |
| `unstack-all` | Take apart every stack on the workspace. Windows of a floating stack are cascaded. |

Moving or resizing a window in a stack moves or resizes the stack as a
whole. Directional focus enters a stack through its active tab.

WPF windows lay their content out to the size GlazeWM gives them, in a
stack, a tile, or by a resize command or grab. GlazeWM asks a window for
its minimum size with the defaults Windows itself hands it; asked with
zeroes, as before, WPF took 0x0 for its maximum, laid its content out at
its minimum size from then on and left the rest of its tab white, until
a resize by its border. A WPF window that sizes itself to its content
(`SizeToContent`) is asked, as GlazeWM changes its size, to lay its
content out to the size it gets, as after a resize with the mouse, until
it answers once. A floating window GlazeWM only moves keeps sizing
itself. With `--verbose`, how each WPF window answers is logged to
`~/.glzr/glazewm/debug.log`, along with a size past the most the window
allows (WPF draws no larger than that).

Closing or removing a tab never changes the stack's size. An unnamed stack
is removed once it holds a single window, which then takes over the
stack's whole slot. A named stack is kept until it is empty, so it stays a
target for windows that open later.

## A stack acts as one window

All windows of a stack share one state, so commands and events that change
a window's state change the whole stack:

- `toggle-floating` floats the stack, tab bar included, at the size of its
  active window. Toggled again, the stack tiles back into its old slot.
- Dragging a stacked window, or resizing it, drags or resizes the whole
  stack, whether it is tiling or floating, also with `grab_and_move`
  ([grab-and-move.md](grab-and-move.md)). A dragged tiling stack drops
  into the layout like a single window.
- `toggle-fullscreen` (or maximizing a stacked window) makes the stack
  fullscreen, without its tab bar; tabs can still be switched with
  `cycle-stack-focus`.
- Minimizing a stacked window minimizes the stack. Restoring it, or
  activating any of its windows from the taskbar, restores the stack.
- A fullscreen stack moved to another monitor goes as a whole.

To take a single window out, use `float-out-of-stack` or the tab's "Float
window" menu item. A window floated out of a tiling stack goes back into it
with `toggle-floating` (or next to the window left over, if the stack was
removed when it had one window left).

Drop a window onto a stack's tab bar (by moving it, not resizing it) to add
it to the stack; a floating window joins a floating stack as is. Dropping a stacked window there brings
its whole stack along.

## Tab bar

Each stack has a tab bar, a rounded strip with one tab per window; the
active tab is highlighted.

- Click a tab to show it; scroll the mouse wheel over the bar to switch to
  the next or previous tab.
- Close a tab's window with its close button (shown on the active and the
  hovered tab by default) or a middle click. This sends it a normal
  `WM_CLOSE`.
- Drag a tab sideways to reorder it. Tabs can't be dragged out of the
  bar: the stack moves as one window, so a drag never splits it up.
- Right-click a tab for a menu with "Close", "Float window" and "Remove
  from stack".
- Hovering a tab whose title is cut off (or that only shows its icon)
  shows the full title in a tooltip.
- A tab whose window requests attention (e.g. flashes in the taskbar) is
  highlighted with `tab_urgent_background` until the window is shown.
- Tabs show their window's icon. Icons that apps set at runtime (as WPF
  apps do) are fetched in the background, so a busy app never stalls the
  bar; until then the window class icon is shown.

The bar sits directly behind the stack's active window in z-order, so
windows that cover the stack cover its tab bar too.

The bar moves along with its stack's move and resize animations. In the
scrolling layout it slides with its column and is cut off at the monitor
edge like the column. A workspace switch slides, fades or zooms it along
with its stack's active window.

The bar is drawn as part of its window: it is opaque, square where it
meets the window, and reaches a few pixels under the window to fill in
the window's rounded corners. With a window border configured
(`window_effects.*.border`), the border goes around the window and its
tab bar together, and the bar's outer corners follow the border. With
`transparency` on the window, the edge of the bar shows through it.

## Config

Every option, with its default: [`stack.yaml`](../config/Stacks.md).

All sizes scale with the monitor's DPI. The tab bar is only drawn on
Windows.

### New windows and popups

Options: [new windows](../config/Stacks.md#new-windows).

A popup opened by a window in a hidden tab (e.g. a save prompt) shows
that tab along with it: Windows hides a window's popups together with
the window, so the popup would otherwise stay invisible.

## Auto-stacking

`stack.auto_stack` puts matching windows into a named stack as they open. Options:
[auto stack](../config/Stacks.md#auto-stack).

- There is one stack per name across all workspaces and monitors. A
  matching window joins it wherever it opens.
- A matching window is attached straight into the stack, with no tiling
  step in between, and becomes its active tab. It only takes focus if the
  OS made it the foreground window, i.e. you opened it yourself.
- Some apps (often WPF) show a window before giving it a title. A window
  with an empty title whose process and class match a rule is held back,
  hidden, until it gets a title or `auto_stack_title_timeout_ms` passes.
  It is then stacked or placed normally. One the shell can't cloak (e.g.
  a window another window owns) is hidden outright meanwhile.
- With `join_untitled`, such a window instead joins the stack right away
  if it's at least `min_width` by `min_height`, and smaller ones are held
  back as above. Its `send_keys_on_join` and `duplicates` wait for its
  title. If the title it gets doesn't match, it leaves the stack and is
  placed as its window rules would have placed it.
- A window that only gets a matching title after it was placed joins the
  stack once. Reloading the config also applies the rules to windows that
  are already open.
- A window that matches but is never stacked (see below) is logged with
  the reason, e.g. `Not auto-stacking window '...' because it has an owner
  window`.
- Dialogs (`#32770`, modal frames), tool windows and, unless
  `allow_owned` is set, owned windows are never stacked.
- Each window joins at most once: a window you take out of its stack is
  never pulled back in.
- Window rules that would move a stacked window or change its state
  (`set-floating`, `move --workspace`, ...) are skipped when it is
  auto-stacked.
- `send_keys_on_join` and `duplicates` only apply to windows that open
  while GlazeWM is running, never to windows stacked at startup or on a
  config reload.
- The `send_keys_on_join` keys are pressed about 250ms after the window
  joins, and only while it is the foreground window, since key presses go
  to whichever window is in front. If it doesn't get the foreground within
  5 seconds, they are skipped and a log line says so.
- `duplicates: "close_older"` closes the other tabs of the stack whose
  process and title are exactly the same, as if their close button was
  clicked. An app may still ask to save them first. With
  `send_keys_on_join`, they are closed once the keys are pressed, since
  closing them can take the foreground away from the new window.

## Staying usable while a popup is open

Apps such as WPF apps disable all their windows while a blocking popup
(e.g. a dialog) is open, including the ones in a stack. Mark an
app's windows with the `stay-interactive` window rule command to keep its
stacked windows usable meanwhile:

```yaml
window_rules:
  - commands: ["stay-interactive"]
    match:
      - window_process: { equals: "MyApp" }
```

- When a window of the app is shown or focused while its marked stacked
  windows are disabled, they are re-enabled. Only windows that are in a
  stack are affected.
- The popup is made floating and shown on top, so it stays visible when
  you click back into a stacked window.
- If the app keeps disabling the windows (e.g. while busy), they are left
  disabled after three attempts per popup.
- Once the popup closes, the app re-enables its windows itself.

The app doesn't expect input in its other windows while the popup is
open, so actions there that conflict with the popup may misbehave. Only
enable this for apps you've checked.
