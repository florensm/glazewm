# Overview

A full-screen view of every workspace as a card of its live windows. Switch to a workspace or
window, move windows between workspaces, search them by title, or close them. Each monitor shows
its own workspaces.

`toggle-overview` (`alt+w`) opens and closes it. It zooms out of the workspace on screen as it
opens, and into the one you pick as it closes.

Its layout and look are set in [`overview.yaml`](config/Overview.md).

## Layouts

[`layout`](config/Overview.md#layout) puts each card where you say: the front card's place, then
each card's after it, the last steps repeating. Without one, the cards sit in rows of three. Its
[examples](config/Overview.md#layout-examples) build a grid, a curved wall, a carousel, a
coverflow, a stack and a fan; copy one and change what you like.

[`presets`](config/Overview.md#presets) keep whole overviews by name, each changing only what
differs; `toggle-overview --preset <name>` opens one, and `F2` switches between them. A preset
with [`dock`](config/Overview.md#area-and-dock) set docks beside the windows instead, staying
open as you work. [`area`](config/Overview.md#area-and-dock) keeps app bars and the taskbar on
show.

[`transition`](config/Overview.md#transition) picks how it comes in and goes (`zoom`, `fade`,
`rise` or `none`), and [`easing`](config/Overview.md#easing) the curve every motion follows.

[`windows.expose`](config/Overview.md#exposé) spreads each card's windows out side by side, so
none covers another: clustered about where they sit, in a grid or in rows, on every card or the
selected one.

[`look`](config/Overview.md#look) frames the cards: an [outline](config/Overview.md#outline)
round the selected one, [shadows](config/Overview.md#shadow), the wallpaper blurred or a color
behind them ([backdrop](config/Overview.md#backdrop)), and a [panel](config/Overview.md#panel)
round them all, its header naming the selection. Names can sit
[on the cards](config/Overview.md#labels), and windows show as
[plain tiles](config/Overview.md#windows) with their icons and titles.

After the last workspace, a **+** card stands for a new one: the workspace
`move --next-empty-workspace` would use. Drop a window on it, or pick it.

## Mouse

| Input | Does |
| --- | --- |
| Click a window | Focus it, switching to its workspace, and close. |
| Click a workspace | Switch to it and close. In a layout that follows the selection, a click on a side card brings it to the front first. |
| Click off every card | Close without changing anything. |
| Drag a window onto a card | Move it to that workspace, beside the window under the cursor. Dropped off every card, it stays. |
| Wheel | Select the next or previous card. |

The card under the cursor leans toward it, and the window under it is selected.

Windows show the borders and rounded corners the WM gives them on the desktop: the selected
one the focused window's border, the rest their own. While a card is selected, the others on its screen dim a little.

## Keyboard

Typing searches, so the overview's keys are ones that type nothing, and `alt` chords.

| Key | Does |
| --- | --- |
| Arrows | Select the card that way. Past a screen's edge, go on to the monitor beside it. Where windows are [spread](config/Overview.md#exposé), go through them on the way. |
| `enter` | Go to what is selected: the window, else the workspace. |
| `alt+1` … `alt+0` | Switch to that workspace and close. |
| `f2` | Open the [settings](#settings). |
| `escape` | Clear the search, else close, back to the window focused at open. |

### Your own keybindings

While the overview is open, your keybindings act on what is selected. Most run on the selected
window: `move --direction`, `resize`, `toggle-floating` and the like change what is shown. A few
act on the overview's selection instead:

| Bound command | In the overview |
| --- | --- |
| `focus --workspace <name>` | Switch to it and close. |
| `move --workspace <name>` | Send the selected window there. |
| `focus --special-workspace`, `move --special-workspace` | The same, for the special workspace. |
| `focus --next-workspace`, `--prev-workspace` and their `-active` forms | Next / previous card. |
| `close` | Close the selected window. |
| `toggle-overview`, `shell-exec`, `wm-*` | Run as usual. |
| `wm-enable-binding-mode` | Nothing. |

## Search

Type to search every window's title and app name (each word must match), and the workspaces'
names. Each window it finds is outlined, and windows it misses go grey and fade on their cards, which stay where they are. The best
match is selected, so `enter` goes to it. A box at the top of the screen shows the query and how
many windows match; finding nothing, it turns red, says "No matches" and shakes. Where the box sits, what it matches and how misses and empty cards look are
set under [`search`](config/Overview.md#search).

On a card with its windows [spread](config/Overview.md#exposé), those it finds glide together
and grow as you type, and the rest shrink away.

Minimized windows are found too: each shows on its card as a tile with its app's icon and title,
where it is restored to, and picking it restores it. `windows.minimized` shows them always, or
never (then a search doesn't find them either).

Picking a match brings the other windows back as the overview zooms into its workspace.

- `backspace` deletes a character, `ctrl+backspace` a word.
- The first `escape` clears the search.

## Settings

`F2` opens a panel of the overview's settings on the screen with the selection. Each change
shows at once, so you can tune it by eye. A setting that does nothing with the others as they
are (`hot_corner.delay_ms` without a corner) is dimmed, and its help says why.

| Key | Does |
| --- | --- |
| `↑` `↓` | Select a setting. |
| `←` `→` | Change it. |
| `enter` | Save the changes into your config files. |
| `backspace` | Put the selected setting back as the files have it. |
| `f2` / `escape` | Close the panel. |

Changes not saved stay while the WM runs, until you save them or reload the config. Saving
rewrites only the lines of the changed settings, in the file that sets them, so your comments and
order stay. If the files changed since the config was loaded, it saves nothing: reload the
config first.

## Monitors

Each monitor shows its own workspaces, and the keyboard starts on the focused one. The arrows go
on to the monitor beside past a screen's left or right edge, and the search box follows the
selection to its screen.

## Scrolling workspaces

A [scrolling](layouts.md#scrolling) workspace's card shows its whole strip. As the
overview zooms into it, the strip grows until it matches the screen, ending on where the
workspace scrolls to, so a window picked off screen lands in view without a jump.

## Special workspace

The [special workspace](special-workspace.md) shows on every monitor's overview, after
the other workspaces. Picking it, or one of its windows, summons it to that monitor.

## Good to know

- Closing without a pick gives focus back to the window that had it.
- Clicking another window closes the overview.
- A stack's hidden tabs show only on cards with their windows
  [spread](config/Overview.md#exposé), and minimized windows only while a search
  finds them.
- Windows opening, closing or moving show up right away.
- Every window's live picture keeps running a few seconds after a close, so a quick reopen shows
  them at once.

---

Every detail, and how it's built: [full reference](features/overview.md).
