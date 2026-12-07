# Overview

A full-screen view of every workspace and its windows, live. Switch to a workspace or window, move
windows between workspaces and monitors, search them by title, or close them. Each monitor shows
its own workspaces.

`toggle-overview` (`alt+w`) opens and closes it. It zooms out of the workspace on screen as it
opens, and into the one you pick as it closes.

Its look and motion are set in [`overview.yaml`](config/Overview.md). A
[preset](config/Overview.md#presets) swaps in a whole other look.

## Layouts

| Layout | Shows |
| --- | --- |
| `expose` (default) | The shown workspace's windows spread out side by side, every stack tab included, under a row of workspace miniatures. |
| `activities` | The shown workspace large, as laid out, under the row of miniatures. |
| `stack` | Every workspace at the same size, top to bottom, the selected one in the middle. |

`Tab` goes through them while it's open. `toggle-overview --layout <layout>` opens on a given
layout; while open, it switches to it, or closes the overview if it already shows it.

After the last workspace, a **+** stands for a new one: the workspace `move --next-empty-workspace`
would use. Drop a window on it, or pick it.

## Mouse

| Input | Does |
| --- | --- |
| Click a window | Focus it, switching to its workspace, and close. |
| Click a workspace | Switch to it and close. |
| Click the background | Close without changing anything. |
| Drag a window onto a workspace | Move it there, beside the window under the cursor; a highlight shows which side. Works within a workspace too. The overview stays open. |
| Middle-click a window, or click its **×** | Close the window. |
| Click a tab on a card's tab bar | Switch to that tab. Drag it off to move that window to another workspace. |
| Wheel | Next or previous workspace. |
| Wheel sideways, or `shift`+wheel | Pan a scrolling workspace's strip, in the `stack` layout. |

## Keyboard

Typing searches, so the overview's keys are ones that type nothing, and `alt` chords. `F1` shows
them all.

`space` goes a step deeper each time: from browsing workspaces, to picking a window in one, to
carrying that window to another workspace.

| Key | Browsing workspaces | Picking a window | Carrying a window |
| --- | --- | --- | --- |
| Arrows, `alt+h/j/k/l` | Select a workspace, or go in among its windows. | Select the nearest window that way, or go back out. | Select a workspace. |
| `home` / `end` | First / last workspace. | First / last window. | First / last workspace. |
| `space` | Look inside the workspace. | Pick up the window. | Drop it on the workspace. |
| `enter` | Switch to the workspace and close. | Focus the window and close. | Drop it on the workspace. |
| `alt+1` … `alt+0` | Switch to that workspace and close. | Same. | Drop it there. |
| `alt+shift+1` … `alt+shift+0` | | Send the window there. | Drop it there. |
| `alt+-` / `alt+shift+-` | The same, for the special workspace. | Same. | Same. |
| `delete` | | Close the window. | |
| `backspace` | | Back to browsing. | Put the window down. |
| `tab` / `shift+tab` | Next / previous layout. | Same. | Same. |
| `escape` | Close without changing anything. | Same. | Same. |

Digits go to the workspace with that name (`0` is `10`), or by card position when no workspace
has a numeric name.

### Your own keybindings

While the overview is open, your keybindings act on it instead of on the desktop behind it:

| Bound command | In the overview |
| --- | --- |
| `focus --direction`, `move --direction` | The arrow that way. |
| `focus --workspace <name>` | Switch to it and close, or drop the carried window there. |
| `move --workspace <name>` | Send the selected window there. |
| `focus --special-workspace`, `move --special-workspace` | The same, for the special workspace. |
| `focus --next-workspace`, `--prev-workspace` and their `-active` forms | Next / previous workspace. |
| `close` | Close the selected window. |
| `toggle-overview`, `shell-exec`, `wm-*` | Run as usual. |
| `wm-enable-binding-mode`, anything else | Nothing. |

The `alt` chords in the table above only apply to keys your config leaves unbound.

## Search

Type to search window titles and process names, on every monitor. A list of matches shows near
the top, best first, and the other windows fade.

- Arrows, `tab` / `shift+tab` and `alt+h/j/k/l` step through the matches, showing each one, on
  whatever workspace or monitor it is.
- `enter` goes to the match. Clicking a row in the list does too.
- `alt` chords and `delete` act on the match: `alt+shift+3` sends it to workspace 3.
- `backspace` deletes a character and `escape` clears the search. With no search left, they step
  back and close as usual.
- `space` types a space once a search has started.

## Monitors

- The keyboard is on one monitor at a time, the focused one at first, marked by a ring around its
  edges. Pointing at another monitor moves it there.
- An arrow with nothing that way on the monitor goes on to the monitor that way.
- Drag a window onto another monitor's workspace, or carry it there with `space`, to move it.

## Scrolling workspaces

A [scrolling](layouts.md#scrolling) workspace's card shows its whole strip, with a lighter frame
around the part on screen.

- `expose` spreads every column, on screen or not.
- `activities` shows only the columns on screen. `strip_view: "whole"` fits the whole strip.
- `stack` shows the strip at its full length. Selecting a window pans the strip to center it; the
  workspace itself only scrolls once you pick a window.

## Special workspace

The [special workspace](special-workspace.md) shows on every monitor's overview, after the other
workspaces, marked with a diamond. Picking it, or one of its windows, summons it to that monitor.

## Good to know

- Closing without a pick gives focus back to the window that had it.
- Focusing a window some other way (e.g. from the taskbar) closes the overview.
- Focus follows cursor is paused while it's open.
- Windows opening, closing or moving show up right away.
- A stack passes as one window for the arrows. Search finds every tab.
- Minimized windows show as icons on their card. Reach them by search.

---

Every detail, and how it's built: [full reference](internals/overview.md).
