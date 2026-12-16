# Overview

A full-screen view of every workspace and its windows, live. Switch to a workspace or window, move
windows between workspaces and monitors, search them by title, or close them. Each monitor shows
its own workspaces.

`toggle-overview` (`alt+w`) opens and closes it. It zooms out of the workspace on screen as it
opens, and into the one you pick as it closes.

Its layout, look and motion are set in [`overview.yaml`](config/Overview.md).

## Layouts

You make your own layouts in [`overview.layouts`](config/Overview.md#layouts), each from two
choices: where the workspaces go (small previews along an edge, hidden, a `vertical` or
`horizontal` list of them all at one size, or a `grid` of them in the middle) and how the selected one's windows show (`spread` out
to find one, or `normal`, as laid out; in a list, spread windows lift off the selected workspace and
spread over it). Without any, there is one, `expose`. Three to start from, named as the rest of
these docs call them:

| Layout | Made of | Shows |
| --- | --- | --- |
| `expose` (default) | `top`, `spread` | The shown workspace's windows gathered in the middle, every stack tab and minimized window included, under a row of workspace miniatures. |
| `activities` | `top`, `normal` | The shown workspace large, as laid out, under the row of miniatures. |
| `stack` | `vertical`, `normal` | Every workspace at the same size, top to bottom, the selected one in the middle. |
| `grid` (write your own) | `grid`, `normal` | Every workspace at the same size in a grid in the middle; arrows go along and up and down it. |

`Tab` goes through your layouts while it's open. `toggle-overview --layout <name>` opens on a given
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
them all, and `F2` opens its [settings](#settings).

`space` goes a step deeper each time: from browsing workspaces, to picking a window in one, to
carrying that window to another workspace.

The arrows go to what lies that way on screen:

- Workspaces on an edge (as in `expose` and `activities`): `←` `→` go along the row of
  workspaces, and `↓` goes down among the shown workspace's windows. `↑` off their top goes back
  up to the row. With the row on another edge, the arrows follow it.
- A `vertical` list (as in `stack`): `↑` `↓` go up and down the workspaces, and `←` `→` go in
  among the selected one's windows. Off the windows' top or bottom edge, an arrow goes to the
  workspace above or below. In a `horizontal` list, the two swap.
- Going in, the selection lands on the window picked there last, else the focused window, else the
  first window wholly on screen.

| Key | Browsing workspaces | Picking a window | Carrying a window |
| --- | --- | --- | --- |
| Arrows | Select a workspace, or go in among its windows. | Select the nearest window that way, or go back out. | Select a workspace. |
| `home` / `end` | First / last workspace. | First / last window. | First / last workspace. |
| `space` | Look inside the workspace. | Pick up the window. | Drop it on the workspace. |
| `enter` | Switch to the workspace and close. | Focus the window and close. | Drop it on the workspace. |
| `alt+1` … `alt+0` | Switch to that workspace and close. | Same. | Drop it there. |
| `alt+shift+1` … `alt+shift+0` | | Send the window there. | Drop it there. |
| `alt+-` / `alt+shift+-` | The same, for the special workspace. | Same. | Same. |
| `shift+←` / `shift+→` | | Send the window to the workspace before / after, and follow it. | Drop it there, and follow it. |
| `delete` | | Close the window. | |
| `backspace` | | Back to browsing. | Put the window down. |
| `tab` / `shift+tab` | Next / previous layout. | Same. | Same. |
| `escape` | Close, back to the window focused at open. | Same. | Same. |

Digits go to the workspace with that name (`0` is `10`), or by card position when no workspace
has a numeric name.

A layout with its workspaces on an edge or hidden can have a few keys of its own, spread windows or
not, and a list too once its windows spread: letters on each window while `alt` is held, `ctrl`
held to enlarge the picked window, and letting go of `alt` to pick, as Alt+Tab does (that one in
any layout). See
[Windows on their own](config/Overview.md#windows-on-their-own).

### Your own keybindings

While the overview is open, your keybindings act on the real windows, and the overview shows them
change. They act on what is selected: the selected window, or while browsing, the selected
workspace's focused window. The selection then follows the focus. So `focus --direction` goes
from window to window through the real layout, and `move --direction`, `resize`,
`toggle-floating` or a stack's commands change what is shown.

A few act on the overview's selection instead:

| Bound command | In the overview |
| --- | --- |
| `focus --workspace <name>` | Switch to it and close, or drop the carried window there. |
| `move --workspace <name>` | Send the selected window there, or drop the carried one. |
| `focus --special-workspace`, `move --special-workspace` | The same, for the special workspace. |
| `focus --next-workspace`, `--prev-workspace` and their `-active` forms | Next / previous workspace. |
| `close` | Close the selected window. |
| `toggle-overview`, `shell-exec`, `wm-*` | Run as usual. |
| `wm-enable-binding-mode` | Nothing. |

The `alt` chords in the table above only apply to keys your config leaves unbound. `escape` goes
back to the window focused at open; what your keybindings did to windows stays.

## Search

Type to search window titles and process names, on every monitor. By default the matches spread
out alone, laid-out windows too; `search_style` can instead fade the rest where they are, with a
list of the matches near the top, best first, or shelve them along the bottom. In a list of
workspaces, the list of matches shows and the other windows fade. In a grid, typing lifts the
selected workspace's windows into the whole grid, the other workspaces fading out, and the
matches show as `search_style` has them; clearing the search puts the grid back.

- Arrows, `tab` / `shift+tab` and `alt+h/j/k/l` step through the matches, showing each one, on
  whatever workspace or monitor it is.
- `enter` goes to the match. Clicking a row in the list does too.
- `alt` chords and `delete` act on the match: `alt+shift+3` sends it to workspace 3.
- `backspace` deletes a character and `escape` clears the search. With no search left, they step
  back and close as usual.
- `space` types a space once a search has started.

## Settings

`F2` opens a panel of the overview's settings beside it: those of the layout it shows, then its
look, wallpaper, animation and effects. Each change shows at once, on your real windows, so you
can tune it by eye. Every setting is listed, and every one goes with every other: one that does
nothing with the others as they are (`zoom` outside a list) is dimmed, and its help says why.

| Key | Does |
| --- | --- |
| `↑` `↓`, wheel over the panel | Select a setting. Clicking one does too. |
| `←` `→`, `space`, or click the arrows | Change it. `shift+←` / `shift+→` change a number five steps at once. |
| `enter` | Save the changes into your config files. |
| `backspace` / `ctrl+backspace` | Put the selected setting / every setting back as the files have it. |
| `tab` / `shift+tab` | Go to the next or previous layout, and its settings. |
| `f2` / `escape` | Close the panel. |

Changes not saved stay while the WM runs, until you save them or reload the config. Saving
rewrites only the lines of the changed settings, in the file that sets them, so your comments and
order stay; a setting not written yet gets a line where it belongs. If the files changed since
the config was loaded, it saves nothing: reload the config first.

## Monitors

- The keyboard is on one monitor at a time, the focused one at first, marked by a ring around its
  edges. Pointing at another monitor moves it there.
- An arrow with nothing that way on the monitor goes on to the monitor that way.
- Drag a window onto another monitor's workspace, or carry it there with `space`, to move it.

## Scrolling workspaces

A [scrolling](layouts.md#scrolling) workspace's card shows its whole strip, with a lighter frame
around the part on screen.

- `expose` spreads every column, on screen or not.
- `activities` shows only the columns on screen. `scrolling_strip: "whole"` fits the whole strip.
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
- Minimized windows show with the others in `expose`, or on a shelf along the bottom with
  `minimized_windows: "shelf"` (laid-out windows too), where picking one restores it, and as icons
  on their card elsewhere. Search finds them too.

---

Every detail, and how it's built: [full reference](features/overview.md).
