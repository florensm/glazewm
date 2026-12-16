# Window overview

The full reference, for working on the WM: every behaviour, edge case and how it's built.
To use the feature, read the [short guide](../overview.md).

A full-screen view of every monitor's workspaces and their windows, live:
each monitor shows its own (see [Monitors](#monitors)). Switch to a
workspace or window, move windows between workspaces and monitors, search
them by title, or close them.

By default it is a calm exposé, as macOS's Mission Control and Windows'
Task View are: the shown workspace's windows spread out over its
wallpaper, and a slim strip of the other workspaces along the top.

On open, each monitor's overview zooms out of the workspace it shows, as
one piece: the windows start exactly where they
are on screen and fly out into the layout, while the desktop shrinks
onto a rounded slab of its wallpaper (or, with `wallpaper.style:
"blurred"`, the wallpaper blurs; see [Wallpaper](#wallpaper)); the names and highlights only fade in as it settles, and fade out
as soon as it closes. On close, it zooms back into the workspace you
picked, by keyboard or mouse alike, and on the other monitors (or all of
them, when cancelled) into the workspace they show, until the windows sit
where they really are. `animation.style` picks a fade instead, or neither (see
[Zoom](#zoom)).

Windows look in the overview as they do on screen, with their
[window effects](#how-it-works): their `transparency`, and on the
workspace each monitor shows, the border and backdrop the WM draws for
them, scaled with them. So opening it shrinks each monitor's workspace as
you see it into the overview, and closing it grows the picked one back.
Windows of other workspaces, and of columns scrolled out of view, get the
overview's own outline instead.

## Layouts

Layouts are the user's own (`overview.layouts`, see [the config
docs](../config/Overview.md#layouts)), each made of two choices:

- `workspaces`: along an edge (`top`, `bottom`, `left`, `right`) as a
  row of miniatures beside a large *scene* of the selected workspace,
  `hidden` (the scene alone), a `vertical` or `horizontal` *list* of
  every workspace at one zoom, or a `grid` of them (a list too, below).
- `windows`: `spread` out in the scene (the exposé) or `normal`, as laid
  out. In a list, spread windows lift off the selected card into a scene
  over it (below); `normal` ones stay on their card.

Every other window option works on a scene whichever `windows` it has:
titles, app icons, letter hints, `Ctrl` enlarging, the minimized shelf
and the search styles. The scene places its windows in one go
(`place` in `native/scenes.rs`, over plain `Placed` facts, so it is
tested off Windows): spread, while the layout or a search spreads them,
or else laid out in the room the shelf leaves, which the slab behind
them and the drop point follow (`Scene::room`). A list's cards take only
`pick_on_release`, until its windows spread.

A list's scene lifts off its card (`Screen::lifted_card`): the card
hides its previews and draws no windows (`card_picture`), the scene
spreads them over the card's windows short of the screen's margins
(`lifted_area`), and lands on, flies out of and goes back into the
card's windows where the card settles (`lifted_tiles`), as the cards
move with the list. Its zoom is still the card's (`zoom_rect`), and it
changes over as `miniature` does whatever `animation.switch` says
(`switch_style`), closing too, as the card hides its windows as the
scene shows them. Its scenes are registered over its cards
(`pacing::registrations`); the one registered with its card on open
registers again once the cards are, rising over them.

A grid is a list laid out by `layout::grid` instead of `stack`: every
card at one scale (`grid_shape`, the columns that show them largest
unless `grid_columns` fixes them), in reading order, a short last row
centered. Its cards are drawn at `GRID_CARD_WIDTH` and only ever scaled
down, and are as wide as a monitor's, a strip letterboxed. It neither
pans nor scrolls smoothly: the wheel steps. The screen reports its
columns to the interaction (`grid_columns`, as it does `nav`), whose
arrows then go along a row, without wrapping, and up and down it
(`Interaction::arrow_target`). While searching, the interaction shows
it as its spread self (`OverviewLayoutMode::shown`), so a search lifts
the selected card's windows into a scene as `Tab` to a spread list
would: its scene spreads over the grid's room below the search box
(`grid_scene_room`, as its `lifted_area`) as every card fades out in
place, and the shelf and the other search styles work as on any scene.
Clearing the query changes back the same way.

In code a layout is an `OverviewLayout`; the overview shows one as an
`OverviewLayoutMode` (its index among the layouts, for `Tab`, and its
settings). What used to branch on the three layouts now asks
`has_scene()`, `is_list()` and `spreads_windows()`. Without any in the
config there is one, `expose` (top row, `spread`). Below, three layouts
are described by name, by what they are made of: `activities` (top row,
`normal`), `stack` (`vertical` list) and `expose`. Tests build the three
from `OverviewNamedLayout::presets`.

Each layout is best at one job. Exposé, the default, spreads the
windows out as large as they go, to find one. Activities shows the
shown workspace as it is laid out, so a window dropped there lands
where it will on screen. Stack shows every workspace at the same size,
strips at full length, to move windows between them.

- **Activities**, for arranging the shown workspace: every workspace in
  miniature in a row along the top (or another edge), their names under
  them, and beside them the shown workspace large and as laid out. Picking another miniature
  slides that workspace in; the title of the picked window shows under it.
- **Stack**, for arranging across workspaces and scrolling strips: every
  workspace at the same zoom, stacked top to bottom with the selected one
  in the middle: just its windows, as the
  workspace looks on screen, at `zoom` of the screen's width, with
  its name beside it. The wheel scrolls through them by how far it turns,
  so a touchpad glides, and settles on the nearest once it rests. Each
  card lines up what its monitor shows with the middle of the screen, so a
  scrolling workspace's strip reaches past either side at its full length.
  Picking a window on a strip pans the strip to put that window in the
  middle, and the wheel turned sideways (or with `Shift`) pans it by hand
  (see [Scrolling workspaces](#scrolling-workspaces)).
  `workspaces: horizontal` lines the workspaces up side by side
  instead, each as wide as its strip, so a long strip pushes the ones
  after it along; `←` `→` and the wheel go along them. `workspace_gap` sets
  the space between them, `workspace_names` puts each name beside, above or
  below its workspace (above, for `beside` in a horizontal stack) or
  hides it, and `unselected_opacity` and `unselected_scale`
  show the workspaces but the selected one fainter and smaller, as
  GNOME's side workspaces are. Moving between workspaces glides over
  `animation.switch_ms`, overshooting by `animation.bounce`.
  `open_style` gives the stack its own open and close: `zoom`,
  `fade`, `none`, or `cascade`, a zoom that brings the workspaces in one
  after another, outward from the selected one. Any layout can cascade:
  along an edge, the row's previews come in that way around the large
  workspace.
- **Exposé** (default), for finding a window: the activities' row of
  miniatures, and below it the shown workspace's windows gathered as one
  cluster in the middle of the room, as macOS's Mission Control does:
  each about where it sits on screen relative to the others, all scaled
  alike, pushed apart only where they'd be under `window_gap` apart. The
  cluster takes at most `max_size` (94%) of the room either way, and
  shows no window larger than it is, so a few windows stay close together
  rather than spread to the edges. Every tab of its stacks shows too, each
  a window of its own. `arrange` lays them out otherwise: `grid`
  gives every window an even cell in reading order, so sizes stay most
  alike, and `rows` arranges them as GNOME's overview does, small windows
  grown up to 1.5× against tall ones. `grow_small_windows` grows
  small windows in the cluster instead, keeping where each sits, and
  `rows_below` switches a crowded workspace to rows once its
  windows would show smaller than that. `window_titles: always` puts each
  window's title on it, not just the picked one's, and `app_icons`
  shows its app's icon large in its middle.
  Opening, they fly out of where they are; closing, they fly back as the
  zoom lands, the picked one over the others and, of a stack, shown on it.
  A window dropped on another lands beside it, on the side nearest the
  cursor, as in the activities; dropped elsewhere it only moves.

Minimized windows show in the exposé too, spread out with the others,
as large as where they're restored to, so they scale alike with the
windows around them (a set size when that's a parked sliver): as a window of
the surface color the wallpaper shows through a little, with its app's icon in the
middle and its title centered
under it, as Windows draws nothing for them. They fade in rather than fly out of the screen. Picking one, by mouse, the arrows or
search, restores it. Dragged onto a workspace, one moves there, still
minimized. With `minimized_windows: shelf`, they wait instead in a row of
small previews along the bottom of the room, under a "Minimized" label,
the other windows arranged above; still picked, searched and dragged as
any window. The shelf is the only place `normal` windows show minimized
ones: laid out, they have none, so `inline` leaves them out there.

On the cards, each window shows its app's icon in its middle.

The row of miniatures comes in two sizes (`workspace_size`): a slim
strip (`"small"`, the default) or larger (`"large"`); `workspaces:
hidden` leaves it out.
Hidden, and with `search_hint: false` (the default), the
activities and the exposé show nothing but the shown workspace: its windows over its
wallpaper (on its panel, with a framed backdrop), as far from every edge
of the screen. Workspaces are still gone through with the arrows along
the row, the wheel and the digit chords, and typing still searches.

The row sits along the top by default. `workspaces` moves it to the
`bottom` (just
over the search line, as Windows' Task View has its desktops), or to the
`left` or `right`, as a column with each name under its miniature, the
scene taking the rest of the width. Its miniatures are as large on any
edge; a column too long for the screen shrinks to fit. The row comes in
from its own edge as the overview opens, and a newly shown workspace
slides in along it, from the side its miniature is on.

`overview.layout` sets the layout `toggle-overview` opens on, and `Tab`
goes through them while it is open (unless a search is on, which it then
steps through). Cards are drawn at the size each layout
shows them, so their text stays sharp.

Selection and hover show as highlights that fade in on the next workspace
or window, settling onto it, rather than travelling over to it: the
selected card in a ring, a hovered one in a soft glow, and the workspace
on screen tinted. A card lifts under the cursor and sinks while held
down, and an arrow or wheel step with nowhere to go bumps the selection
that way. A dragged window pops up under the cursor and trails it, and
once let go of flies into the card it lands on, or back home if it moved
nowhere. Flourishes can join in, most off by default (see
[Experimental effects](#experimental-effects)): a ripple and a burst of particles out of the card
a window lands on, a soft glow following the selection, and more. In the
activities, a newly shown workspace slides in from the side its miniature
is on while the last one slides out the other way, as a workspace switch
does (`animation.switch` picks a fade, or the windows flying out of their
miniature instead). A click on a workspace goes there at once, zooming
into it as `Enter` does: in the activities, a workspace not shown yet
starts coming in, and its windows land where they really are as the zoom
ends.

The special workspace's card comes after the others (see
[Special workspace](#special-workspace)).

After the last workspace there is a **+** for a new one: the workspace
`move --next-empty-workspace` would use, i.e. an unused workspace from the
config or, with `general.dynamic_workspaces` on, a new dynamic one (see
[Dynamic workspaces](./dynamic-workspaces-and-urgency.md)). Drop or send a
window on it to move the window there, or pick it to switch to it. There is
no **+** when the monitor already shows an empty workspace, or when there
is nowhere to go.

## Usage

### Commands

| Command | Behaviour |
| --- | --- |
| `toggle-overview` (`alt+w` in the sample config) | Open the overview on `overview.layout`. While open, switch back to that layout, or close it if already showing it. |
| `toggle-overview --layout <name>` | Open the overview on that layout of `overview.layouts`. While open, switch to it, or close it if already showing it. An unknown name is an error. |

### Mouse

| Input | Behaviour |
| --- | --- |
| Point at a window | Pick it: it is highlighted, and in the activities its title shows. The stack leaves its strip where it is. |
| Click a window | Focus it, switching to its workspace, and close. |
| Click a workspace | Switch to it and close, zooming into it. |
| Click the background | Close without changing anything. |
| Drag a window onto a workspace | Move it there, laid out where dropping it there on screen would put it: beside the window under the cursor, on the side nearest the cursor, which a highlight shows; or into the column there in a scrolling layout. Works within a workspace too, to rearrange it. A window that isn't tiling, or dropped on the special workspace or on a miniature in the activities, only moves. The overview stays open. |
| Middle-click a window | Close the window. |
| Click the **×** on the picked window | Close the window. It shows on the top-right corner of the window under the cursor, or picked with the keyboard, in the activities' and the exposé's large view. |
| Click **F1 Shortcuts** | Show or hide the keyboard shortcuts. |
| Wheel | Show or select the next or previous workspace. |
| Wheel sideways, or `Shift` + wheel | Pan the stack's selected strip, half a monitor per notch, as far as keeps the middle of the screen on it. |

### Keyboard

Typing searches: every letter, digit and symbol goes to the
[search](#search), from anywhere, so no command is on a key that types.
Commands are on the keys that type nothing (arrows, `Tab`, `Delete`,
`F1`, ...) and on `Alt` chords.

The keyboard goes one step deeper with each `Space`: browsing workspaces,
picking a window inside one, then carrying that window to another
workspace. Like GNOME's overview, it shows no key hints: `F1`, or the
**F1 Shortcuts** chip beside the search field, opens a sheet of them,
which any key or click closes.

An arrow goes to what lies that way on screen:

- **Activities** and **exposé**: `←` `→` go along the row of
  workspaces, and `↓` goes down into the shown workspace's windows, which
  lie below the row. Among the windows, the arrows go to the nearest
  window that way, and `↑` off their top edge goes back up to the row.
  With the row on another edge, the arrows follow it: along a bottom row
  `↑` goes into the windows; along a column on the left, `↑` `↓` go
  through the workspaces, `→` goes into the windows and `←` off their
  left edge comes back (mirrored on the right).
- **Stack**: `↑` `↓` go up and down the stack of workspaces, and `←` `→`
  go in among the selected one's windows, on its card, as `Space` does.
  Among the windows, the arrows go to the nearest window that way, `↑`
  or `↓` off their edge goes to the workspace above or below, and `←` or
  `→` off it to the monitor that way. Side by side
  (`workspaces: horizontal`), they swap: `←` `→` go along the stack
  and `↑` `↓` go in.
- Going in, the cursor lands on the window picked there last, else the
  WM's focused window if it is there, else the first window wholly in
  view (not a column cut off at the screen's edge).
- With nothing that way on the monitor, an arrow goes on to the monitor
  that way (see [Monitors](#monitors)), or bumps when there is none.

| Key | Browsing workspaces | Picking a window | Carrying a window |
| --- | --- | --- | --- |
| Arrows | Select a workspace, or go in among its windows where an arrow points at them. | Select the nearest window that way, or go back out. | Select a workspace. |
| `Home` / `End` | First / last workspace. | First / last window. | First / last workspace. |
| `Alt`+`1`–`9`, `0` | Switch to that workspace and close. | Same. | Drop it there. |
| `Alt`+`Shift`+`1`–`9`, `0` | | Send the selected window there; the next window gets selected. | Drop it there. |
| `Alt`+`-`, `Alt`+`Shift`+`-` | The same two, for the [special workspace](#special-workspace). | Same. | Same. |
| `Shift`+`←` / `→` | | Send the selected window to the workspace before / after this one on the monitor, and follow it there. | Drop it there, and follow it. |
| `Space` | Look inside the selected workspace. | Pick up the selected window. | Drop it on the selected workspace. |
| `Enter` | Switch to the selected workspace and close. | Focus the selected window and close. | Drop it on the selected workspace. |
| `Delete` | | Close the selected window. | |
| `Backspace` | | Back to browsing. | Put the window down. |
| `Tab` / `Shift`+`Tab` | Switch to the next or previous layout. | Same. | Same. |
| `F1` | Show the keyboard shortcuts. | Same. | Same. |
| `F2` | Open the [settings panel](#settings-panel). | Same. | Same. |
| `Escape` | Close, back to the window focused at open (see [Your own keybindings](#your-own-keybindings)). | Same. | Same. |
| Any letter, digit or symbol | Start or extend a [search](#search). | Same. | Same. |

While a search is on, some of these keys work on it instead: see
[Search](#search).

Why these keys: with every typed character searching, a command on `x`,
`s`, `n`, `h` or a digit could never be told from the start of a query.
Keys that type nothing can, and so can `Alt` chords, which Windows never
turns into characters. The chords mirror the sample config's workspace
keybindings (`alt+1`, `alt+shift+1`, `alt+-`), so the hands stay where
they are on the desktop.

Digits go to the workspace named after them (`0` is `10`), like a
`focus --workspace` binding would: one with a card on any monitor, or an
inactive one from the config. When no workspace has a numeric name, they
go by the cards' positions instead.

#### Your own keybindings

While the overview is open, the WM's keybindings act on the windows
themselves, and the overview shows them change. They act on what is
selected in it: the WM first focuses the selected window, or, while
browsing, the selected workspace's focused window, switching to its
workspace behind the overview if need be. The selection then follows the
WM's focus. So `focus --direction` (`alt+h` `j` `k` `l` in the sample
config) goes from window to window through the real layout, `move
--direction`, `resize`, `toggle-floating` or a stack's commands change
what is shown, and the next keybinding acts on wherever the focus went.
While a window is carried, or on a workspace yet to be made, they act on
the WM's focus as it is. They are read from your config, whatever keys
they are on.

A few act on the overview's selection itself, as its own keys do:

| Command bound | In the overview |
| --- | --- |
| `focus --workspace <name>` | Switch to it and close (or drop the carried window there). |
| `move --workspace <name>` | Send the selected window there, or drop the carried one. |
| `focus --special-workspace`, `move --special-workspace` | The same two, for the special workspace. |
| `focus --next-workspace`, `--prev-workspace`, and their `-active` forms | Select the next or previous workspace, as the wheel does. |
| `close` | Close the selected window. |
| `toggle-overview`, `shell-exec`, and the `wm-*` commands but `wm-enable-binding-mode` | Run as ever, on the WM's focus as it is. |
| `wm-enable-binding-mode` | Nothing: a mode's keybindings are often on bare keys, which would then be taken from the search. |

A keybinding with several commands does the first of them the overview
has a use for (`move --workspace 1` of a binding that moves a window and
follows it), unless one of them runs as ever, in which case they all do.
The `Alt` chords in the table above are the overview's own, for keys
your config leaves unbound; a key your config binds goes by this section.
Regular keybindings are back as soon as the overview closes, however it
closes.

Closing without a pick (`Escape`, a click on nothing, or
`toggle-overview` again) goes back to the window focused as it opened,
on its workspace; what the keybindings did to windows stays. A window
moved off that workspace meanwhile isn't followed there: its workspace
is gone back to instead. While the overview is open, the cursor doesn't
jump (`cursor_jump`) to what gets focused, which would move it behind
the overview.

### Monitors

Each monitor shows the workspaces on it, and the keyboard is on one
monitor at a time: the focused one at first. A ring in `look.colors.accent`
around its edges shows which.

- An arrow with nothing that way on a monitor goes on to the nearest
  monitor that way that lines up with it: past either end of its row or
  stack, across it (e.g. `↑` in the activities, or `←` `→` in the stack
  from a workspace with no windows), or off an edge of the windows that
  doesn't lead back to the workspaces. Along the row or stack, it lands on the nearer end of the
  next monitor's; across it, on the workspace that monitor shows. With no
  monitor that way, it bumps. `Home`, `End` and the wheel stay on the
  monitor.
- Pointing at another monitor moves the keyboard there.
- Drag a window onto a workspace on another monitor, or carry it there
  with the keyboard (`Space`, arrows, `Space`), to move it there.
- Digits going by the cards' positions count on the monitor with the
  keyboard.
- An inactive workspace picked on a monitor (the **+**, or a digit's) is
  activated on it, unless `bind_to_monitor` binds it to another.

### Search

Typing goes to the search from anywhere: there is no key to start one.
It matches window titles and process names, on every monitor: where
they hold the query as typed, best where it comes first; only when no
window does, where they hold its letters in order with gaps ("vsc" finds
"Visual Studio Code"), best where they're closest together. While
idle, a "Type to search" field sits at the bottom of every monitor; once
something is typed, a search box takes its place near the top: the
query, which match it is on (e.g. "2 of 5"), and a list of the matches,
best first, each with its app's icon, its title and process with what
matched lit in `look.colors.search`, and its workspace. The list shows six at
a time and scrolls to keep its match in view. A scene shows the field
alone, without the list, unless its windows stay laid out with the rest
dimmed (`normal` with `search_style: dim`, as the activities have it):
its matching windows are the results, and a list would only cover them.
Windows that don't match
fade to a quarter, workspaces with none dim as a whole, and on a scene
the matches grow a little. On a scene, as
`search_style` has it: the matches spread out over the room alone,
growing as the query narrows, and the rest fade out (`spread`, the
default, laid-out windows too); nothing moves and the rest fade to a
quarter where they are (`dim`); or the matches gather in the room (laid
out, they stay as laid out, in the room left) while the rest wait on
the shelf along the bottom, under "Not matching" (`shelf`). With no
match left, every window stays. `search_scope: all` gathers every
workspace's matches into the room, spread, laid-out windows too.

All of that moves as a switch does unless `animation.search_easing` and
`animation.search_ms` give it a pace of its own: any easing, e.g. a
quick `ease_out_cubic` over `120` ms, or `search_ms: 0` for none at all.
Only what a change to the query or its matches moves takes it; stepping
through the matches still moves at a switch's pace.

With `search_scope: "all"`, the room takes in the matches of
every workspace of its monitor too, each tagged with its workspace's
name, laid out with the shown workspace's windows as the search mode
has them (only the shown workspace's misses wait on the shelf or dim).
The room stays put while stepping through the matches, even to another
workspace's; pointing at one puts the list on it, and picking one goes
to its workspace, zooming into it there. Clearing the query brings the
selected workspace back as a switch to it would.

- Typing never moves the view: the list goes to the best match, and the
  ring and title tag mark it wherever it shows, but the selected
  workspace, window and monitor stay where they are.
- `Tab` / `Shift`+`Tab`, the arrows (`↓` `→` next, `↑` `←` previous) and
  `Alt`+`H` `J` `K` `L` step through the matches, around the ends, and
  `Home` / `End` go to the first and last. Each step shows the match,
  moving there the way the arrows would, to another workspace or monitor
  too. The search stays on: keep typing to narrow it down.
- Pointing at a match, or at its row in the list, puts the list on it;
  clicking a row goes to that match.
- `Enter` goes to the match the list is on. Without a match it does
  nothing. A minimized match is restored as it is gone to, as
  `toggle-minimized` would.
- `Backspace` takes back a character, and `Escape` clears the query,
  leaving the selection where the last step put it. `Ctrl`+`Backspace`
  clears it too, but never closes the overview. With no query left
  they do what they always do: `Backspace` steps back, `Escape` closes.
- `Space` types a space once there is a query, for titles of several
  words. To pick up a match with `Space`, step to it and clear the query
  first.
- The `Alt` chords and `Delete` act on the match the list is on as on
  any window: `Alt`+`Shift`+`3` sends it to workspace 3.

While carrying a window, stepping through a search's matches aims the
drop at their workspaces, and `Enter` drops it on the workspace of the
match the list is on.

#### Keys of the scene

Three options, all off by default, give a scene's windows, spread or
laid out, keys of their own (`pick_on_release` works on a list too):

- `letter_hints: alt`: while `Alt` is held, each window shows a letter,
  in reading order with a search's matches first, from
  `asdfgqwertyuiopzxcvbnm` (`H` `J` `K` `L` move); `Alt` + a letter picks
  its window. A keybinding of your own on that chord wins.
- `enlarge_key: ctrl`: holding `Ctrl` enlarges the picked window to
  most of the screen, the rest dimmed; letting go puts it back.
- `pick_on_release: true`: opened by a keybinding whose modifier is
  still held (e.g. `Alt` of `Alt`+`W`), letting go of it picks the
  selected window, or workspace, once the selection has moved, as
  Alt+Tab does; if it hasn't, the overview stays. Until that modifier
  is let go of, it shows no hints and peeks at nothing.

### Settings panel

`F2` opens a panel docked to the right of the overview on the monitor
the keyboard is on (the left, when its workspaces are along the right),
listing the
settings of the layout it shows, then the overview's own: its look,
wallpaper, animation and effects. Every setting is listed, so the list
doesn't jump as values change; one that does nothing as the rest are set
(`zoom` outside a list of workspaces, `arrange` without spread windows,
`wallpaper.blur` when `framed`) is dimmed, and the reason, from its
catalogue entry's `inert`, shows over its help.

Each change goes to the WM, which sets it on the config the overview is
drawn from and sends a new frame, so the open overview shows it as it
always draws: a layout's settings move the cards to their new size as a
switch of layouts does, and colors, fonts and effects redraw. Nothing
in the panel imitates the overview, so what it shows can't drift from it.
`animation.style` and a layout's `open_style` show on the next open.

| Key | Settings panel |
| --- | --- |
| `↑` / `↓`, `Home` / `End`, wheel over the panel | Select a setting. Clicking a row does too. |
| `←` / `→`, `Space`, or click an arrow | Step it: on to the next choice, going round, or a number up or down by its step. |
| `Shift`+`←` / `→` | Step a number five steps. |
| `Enter` | Save. |
| `Backspace` | Put the selected setting back as the config files have it. |
| `Ctrl`+`Backspace` | Put every setting back. |
| `Tab` / `Shift`+`Tab` | Switch layout, and list its settings. |
| `F2` / `Escape` | Close the panel; the overview stays open. |

The panel takes every key while open, typing included. Every setting
goes with every other; a choice that would make the overview's settings
unusable all the same (see `OverviewConfig::problem`) is skipped, and
when none is left, the panel says why along its bottom.

Changes stay in the running WM until saved, put back, or the config is
reloaded, which drops them. A dot marks each changed setting, and the
title counts them.

Saving writes each changed setting into the config file that already
has most of its keys (the main one for a setting no file has), changing
only its line or adding one where it belongs, so comments, order and
quoting elsewhere stay (`wm/src/config_edit.rs`). Before writing, it
reads the files again and checks they still load as what was loaded,
and that the edited files load as what is shown; either failing writes
nothing. Each file is written to a temporary file next to it and renamed
over it. A setting inside a mapping written on one line
(`look: { corner_radius: 8 }`) is refused rather than the line rewritten.

The settings, their steps and choices are listed once, in
`wm/src/overview/settings/catalogue.rs`; each reads and writes its field
through the field's own serde, so the panel can only set values the
config would load.

### Special workspace

The [special workspace](./special-workspace.md) shows on every monitor's
overview, wherever it is, after the other workspaces. It is tinted with
the accent color and marked with a diamond before its name. While it is
inactive or empty, it shows "Drop windows here".

- `Alt`+`-` works like `Alt` with a digit for it, and `Alt`+`Shift`+`-`
  like `Alt`+`Shift` with one: switch to it, send the selected window
  there, or drop the carried window there. Digits going by the cards'
  positions skip it. It is reached like any other workspace.
- Picking it, or one of its windows, summons it to the monitor it was
  picked on, like `focus --special-workspace`. Dropping a window on it
  moves the window there, wherever it is (activating it on that monitor
  if it was inactive).
- A search counts its windows once: on the monitor it is displayed on, if
  any, else on the first.

### Focus

Closing the overview without a pick gives focus back to the window that had
it. Focusing another window some other way (e.g. clicking the taskbar)
closes the overview. Focus-follows-cursor is paused while it is open.

Workspaces and windows changing while it is open (a window opening,
closing, or being moved) show up in it right away.

### Stacks

A [stack](./stacks.md) shows on its card the way it does on screen: its
shown window, with its tab bar drawn by the same code as the real one.

- The arrow keys pass over a stack as one window, its shown tab.
- Click a tab on a card's tab bar to switch to that window, or drag it
  off to move that window out of its stack and onto another workspace.
- Search finds the other tabs too; the one picked is highlighted on its
  stack's tab bar, and `Enter` switches to it.
- The border of a stack's window goes around its tab bar as well, which
  takes the place of its title strip.

### Scrolling workspaces

A workspace with the scrolling layout shows its whole strip on its card,
not just the part on screen, and its miniature grows up to twice as
wide. Large in the activities, it shows only the columns on screen, cut
off at the monitor's edges as on the desktop; with `scrolling_strip: "whole"`
its whole strip is scaled to fit instead. The exposé spreads every
column, on screen or not. In the stack,
a strip shows at its full length, up to four monitors wide, reaching past
the screen's sides. On a card, a lighter frame
marks out the part on screen. A strip wider still is scaled to fit, with
room left above and below. Columns scrolled out of view can be picked,
dragged and searched like any other window; picking one focuses it, which
scrolls it into view.

In the stack, a window picked on a strip with the keyboard or a step
through a search goes to the middle of the screen, the strip panning under it; one pointed
at stays where it is, under the cursor. Selecting another workspace lets
the strip slide back to what its monitor shows. The pan is the
overview's alone: the workspace itself only scrolls once a window is
picked with `Enter` or a click, which focuses it. A card no wider than
its monitor doesn't pan. Nothing pans in the activities.

Columns scrolled out of view are left out of the activities' large view
by default, so the mouse and arrows don't reach them there; search,
their miniature, the stack and the exposé still do.

The zoom on open and close starts and ends on the columns that are on
screen, those cut off at its edges too, the others reaching off its sides
as they do on the desktop, fading. A column the WM draws by a peek, as it
would reach onto another monitor, zooms to where the layout puts it, not
to its real window, which the WM keeps elsewhere.
Picking a column out of view zooms into where the strip has scrolled to
show it.

### Zoom

| `animation.style` | Open | Close |
| --- | --- | --- |
| `zoom` (default) | Everything zooms out of the workspace on screen as one. | Everything zooms into the picked workspace until it fills the screen. |
| `fade` | It fades in over the desktop, settling from 5% larger. | It fades out, growing, onto the desktop with the pick carried out. |
| `none` | At once. | At once. |

`animation.easing` paces both, as any animation's `easing` does: a
spring (`spring(1, 1200)` by default, settling as fast as it can without
overshooting; any `spring(damping_ratio, stiffness, epsilon)`), which
takes as long as it needs to settle whatever `animation.open_ms` and
`animation.close_ms` say, a named curve (`ease_out`, `snappy` for a fast
start and a crisp stop, ...) or `cubic_bezier(x1, y1, x2, y2)`.
A curve or spring overshooting makes the zoom swing past and back; the
fades stay within their range. `animation.open_easing` gives the open a
pace of its own.

A spring zoom ends once nothing on screen is more than half a pixel from
where it lands, landing there exactly, rather than creeping the last
fraction of a pixel: `spring(1, 800)` over 600 px ends at about 335 ms
instead of 415 ms. The spring's own `epsilon` still bounds it.

| `animation.switch` | A workspace newly shown in the activities |
| --- | --- |
| `slide` (default) | Slides in from the side its miniature is on, the last one sliding out the other way. |
| `fade` | Fades in in place as the last one fades out. |
| `miniature` | Its windows fly out of its miniature, the last one's back into theirs. |


### Wallpaper

| `wallpaper.style` | Behind the overview |
| --- | --- |
| `framed` (default) | The wallpaper, sharp, on a rounded panel over `wallpaper.color`: the desktop shrinks as a whole. |
| `blurred` | The wallpaper over the whole screen, blurred by `wallpaper.blur` and tinted by `wallpaper.tint`. |

The framed panel sits where the shown workspace does: in the activities
and the exposé, behind the large workspace, `wallpaper.padding`
past its windows, sliding with it; in the stack, under the
selected card, whose background then covers it. It starts out over the
whole screen and shrinks with the zoom, its corners rounding off and its
shadow fading in as it does, so nothing jumps as it opens or closes.
The color around it fades in over the plain wallpaper, never over the
desktop, so windows and their borders don't show through it, standing
still while their previews zoom away.

## Config

Every option, with its default: [`overview.yaml`](../config/Overview.md). The sample config sets
only the main choices.

```yaml
keybindings:
  - commands: ["toggle-overview"]
    bindings: ["alt+w"]
```

## How it works

The overview runs on a thread of its own, with its own message loop and a
full-screen window per monitor, so drawing and animating it never waits
on the WM. The WM thread posts it what
to show, and gets the user's picks back through its event loop, which
carries them out through the regular commands (`focus`, `move`, `close`).

Everything on screen is a composition visual on the screen's window,
composited by DWM, so a frame of the animation only moves things around
and never redraws pixels. They are called thumbnails below, as they keep a
DWM thumbnail's model (registered on a window, the last on top, placed by
a source rect, a destination and a clip), but they can turn in 3D, which
DWM thumbnails can't:

- The window previews are live `Windows.Graphics.Capture` captures of the
  real windows (or of their companion overlay, e.g. a recolored copy drawn
  by a theming tool, as during animations), drawn into composition
  surfaces on the composition thread as each frame comes. A capture is
  shared by every preview of its window, starts as the preview registers
  and stops once the last goes, so nothing is captured while the overview
  is closed. Its corners are rounded as DWM rounds the window's. An open
  waits up to 200 ms for the first frames of the windows it zooms out of,
  so the zoom sets off from them; any later fades in as it comes.
- Under the preview of each window on screen are captures of its own
  backdrop and border overlays, their alpha kept, placed and scaled as
  the window is, and every preview takes its window's `transparency`,
  which captures don't carry. Those of the workspace zoomed out of or into ride with
  its windows throughout, as on the desktop. The other workspaces' hide
  while a zoom moves everything, sparing DWM their thumbnails in motion,
  and fade in once it rests, but for the focused window's: a pick
  focuses the picked window before the zoom into it, so it zooms in
  already looking active. The overlays of
  windows off screen are hidden, which DWM
  composes for no thumbnail; cloaked instead, they showed in previews as
  small, stale boxes.
- The card backgrounds, captions, borders, labels and the search are drawn
  once into composition surfaces, and shown as thumbnails of those, so
  they scale with their card. Their text is laid out and rasterized by
  DirectWrite (grayscale, since the pictures are translucent). Cards keep
  their pictures from one open to the next (up to 12), so an open draws
  only the cards whose content changed.
- Highlights are one small picture each, its corners shown as drawn and
  its edges stretched, so they resize without being redrawn.
  Moving the selection or the cursor therefore redraws nothing.
- Thumbnails are registered on open and on switching layouts, and
  otherwise only again when windows come, go or move. On open, only the
  shown workspace's previews, which are what zooms, register before the
  first frame. The rest follow from the next on, about 2 ms of
  registering a frame, bottom to top, as thumbnails stack in the order
  they're registered: the other scenes' windows, the cards, then
  the highlights and the search. Each window and card fades in over
  `highlight_ms` as it comes. A pick or cancel registers what's
  left at once, as the zoom may land on it. A window's title
  changing redraws its title, nothing else. Neither does moving the
  focus re-register anything, as borders and backdrops the WM hides keep
  their thumbnails, hidden; nor do tiles trading places, as tiles never
  overlap, so their order among themselves doesn't show. The thumbnails
  shown stay up until their replacements are placed, so nothing blinks
  out in between.
- Each monitor's overview window covers the whole monitor, the space
  app bars or the taskbar reserve included, while its cards and its
  large view show the working area, where the windows are. The zoom
  sets off from the working area where it really is, and what the
  backdrop shows around it (over the bars) fades in, so nothing jumps.
- The backdrop is a composition visual of the wallpaper, baked as for the
  window backdrops: sharp at first, with a blurred copy and the tint
  fading in over it. A framed backdrop instead moves and scales a sharp
  copy, clipped to a rounded rect, on every frame of the zoom, as the
  thumbnails are. Its shadow is a black rounded rect under it, its edge
  softened as a Gaussian blur's by gradients around it, the way borders'
  glows are drawn, so resizing it each frame only moves sprites. A
  `LayerVisual`'s drop shadow, as it was, is drawn offscreen and blurred
  anew whenever its size changes: about a whole screen every frame.

Nothing animates behind the overview: a window moved while it is on screen
lands at once, and its preview follows it there.

Animations step once per refresh of the focused monitor, and the loop
sleeps while nothing moves. Cards and windows move on springs, damped
by `animation.bounce` (critically at `0`), so a key press mid-animation retargets
them smoothly. Each step follows the spring's exact motion over the
frame, so it moves alike at any refresh rate, and even a short
`animation.switch_ms` can't blow up; a bouncier spring dies away as fast,
only swinging past its target on the way. None of it draws anything: it
moves and scales the same thumbnails as before.

A hovered card leaning toward the cursor (`effects.lean`) also turns in
3D to face it, on springs as it moves: everything on the card, and its
hover glow, turns by the same matrix about the card's center, seen in
perspective from 1.3 screen widths away.

Scene windows and cards' fades move at the pace of whatever sent them,
taken as their target changes: a search's (`animation.search_easing`),
or a switch's. Laid out again for something else, a window already
heading where it belongs carries on at its own pace. A search on a
curve rather than a spring starts the curve over from where a window is
whenever the query sends it elsewhere mid-way; a spring taking over from
a curve keeps its speed. A config's `spring(damping, stiffness)` moves
them as it would itself, up to their most bounce (`0.8`); an overdamped
one moves critically damped, settling as late.
A window's opacity and growth never overshoot, whatever the curve. A
search's misses on a scene fade through the window's own opacity, so a
dimmed miss fades to a quarter rather than jumping there first.

The WM's keyboard hook takes every key press that matches a keybinding
before any window sees it, the overview's included. While the overview
is open, the WM runs such a keybinding on what is selected there, or
hands it to the overview as what it means there (see
[Your own keybindings](#your-own-keybindings)). The overview tells the
WM what is selected whenever that changes, and the WM focuses it right
before running a keybinding, rather than as it changes: following the
cursor across windows would otherwise switch workspaces behind the
overview at every move. Once the keybinding ran, the WM tells the
overview to follow its focus, after the frames showing what it did, so
the selection moves on the overview's own thread in order with them.
It goes by whether the overview is open, which
every close clears, so nothing can leave the keybindings switched off;
if the overview can't be reached at all, it is marked closed and the
keybinding runs.

The focused monitor's window takes the foreground while open, so keys go
to the overview rather than to the window behind it; if Windows refuses it
the foreground, the overview closes rather than stay up while keys go
elsewhere. The other monitors'
windows never take it when clicked, so the keys go to whichever monitor
has the keyboard. When a pick changes focus, the WM switches
workspace and focuses the new window (scrolling its strip into view)
right away, and the overview's zoom into that workspace waits for it (at
most 400ms), so it heads to where the windows land. Meanwhile the
search, highlights and names go at once, the picked window rises over
the rest, and windows of other workspaces fade out where they are; a
workspace zoomed into from another one doesn't slide in, its windows
fading in where they land with the zoom. The cards hold still
meanwhile, so it heads straight there even while the layout would still
be moving (e.g. the stack panning to the picked window). A strip
centered on its picked window stays so while the WM scrolls the real
strip behind it: where the card goes doesn't depend on that scroll. In the
activities, a scene still coming in is blended onto where it settles as
the zoom closes, so its windows arrive exactly on the real ones however
far along it was.

Everything a screen shows is placed through one camera: at rest it shows
the layout as is, and mid-zoom it maps where the zoomed workspace shows its
monitor onto the whole screen, so windows, cards, names and highlights
move as one, and the pointer is mapped back through it. The overview only hides once the
zoom ends, so the OS never picks a window to activate in between, and the
real windows are already where their previews end up.

With `GLAZEWM_PERF` set, each open and close logs one line to
`~/.glzr/glazewm/perf.log`, e.g. `Overview open perf: first frame 9.8 ms, 31 frames, work p50 0.42 ms /
p95 1.10 ms / max 2.30 ms, 0 missed (period 6.9 ms).`: how soon its
first frame showed, how long each frame's work took, and how many frames
came over 1.5 periods apart. Open and close the overview by hand a few
times and compare the lines between builds.

## Experimental effects

Flourishes under `overview.effects`. They still work, but aren't part of
the overview's settled look and may change. All are off but
`window_lift` and `dim`, which the sample config sets too.
Each is listed under [Effects](../config/Overview.md#effects).
