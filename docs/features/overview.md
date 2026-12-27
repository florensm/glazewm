# Window overview

The full reference, for working on the WM: every behaviour, edge case and how it's built.
To use the feature, read the [short guide](../overview.md).

A full-screen view of every monitor's workspaces, each a card of its live windows over the
wallpaper dimmed. Each monitor shows its own workspaces, then a **+** card for the workspace
`move --next-empty-workspace` would use (when that isn't an existing one), then the
[special workspace](special-workspace.md), shown on every monitor as on its own.

On open, each monitor zooms out of the workspace it shows: its card starts covering the screen,
exactly over the real windows, and shrinks into the layout. On close, the picked workspace's
card grows back over the screen (on the other monitors, the one each shows), and the overview
hides once the real windows sit where the card's pictures end.

## Layouts

One layout, `overview.layout` (see [the config docs](../config/Overview.md#layout)): the front
card's place, then each neighbour's after and before it, each place keeping what it doesn't set
from the one before, the last `repeat` steps repeating past the list (`layout/places.rs`).
`center` moves the shown cards together so their middles span the room's middle, which lets a
grid of any number of rows sit in the middle. The default is a grid of three columns
(`OverviewLayout::grid`). The config docs' examples (grid, curve, carousel, coverflow, stack,
fan) are read by `layout/examples.rs` and checked for their shapes, so they can't drift from the
code. Cards are drawn back to front by depth, turned about the ring's pivot.

With `follow_selection`, a click on a side card brings it to the front; a click on the front one
picks it. Cards out of sight (round the back of a ring, past `shown`) are left out of drawing
once each motion ends.

## States

`overview.states` moves cards from their layout's places by what they are: their workspace by
name, displayed, empty, a search's hit or miss, hovered, selected, applied in that order by
`layout::stated`. Hovered and selected wait on the cursor and the keys; hit-testing falls back
to a hovered or selected card's place without them (`Screen::settled_pose`), so a state that
moves the card under the cursor away doesn't make it flicker.

## Windows on cards

`overview.windows` gives windows on cards a gap all round, their own corners, and a badge with
their app's icon and title. Each window's scale and corners are expressions of its card's
`Real`, the same property the zoom grows a card into the desktop by, so the look fades out as
the card becomes the desktop and the zoom still ends on it exactly. Badges are drawn once per
window into a composition surface every copy of it shows; icons come from the tab bars' icon
cache (`window_icons`), which tells the screen's window as a slow app's icon arrives.

## Exposé

`overview.windows.expose` spreads a card's windows out side by side. `expose.rs` works out where
each goes, pure, in the card's own pixels: `cluster` (pushed apart from where they sit), `grid`
or `rows`. A window's middle, size and how far it is spread (`Spread`) are springs in its
property set, and every copy's offset, scale, corners and badge are expressions of them and of
the card's `Real`, so the zoom still ends on the desktop as it is and nothing is stepped per
frame. With `cards: selected`, `Spread` springs as the selection changes; a screen the selection
left keeps its last card spread.

A stack's hidden tabs are drawn only as far as they are spread. A search on a spread card
arranges its hits alone (`Card::is_gathering`), and `MissShrink` shrinks the misses as they fade.
Clicks, drags and the arrow keys go by where windows are spread to; a drop on a spread window
lands on the same point of it where it sits on the desktop, so the WM places it as ever.

## Transitions

`transition` sets how the overview comes in and goes. `zoom` takes the desktop into its card
and back; `fade` and `rise` leave the desktop where it is and bring the cards and dimmed
wallpaper in over it, fading, growing or rising, and take them away the same way. `none` is
instant. Motions ease along `easing`, a preset, a cubic Bézier or a spring, over `duration_ms`;
`open`, `close` and `moves` (selecting, hovering, searching) can each take their own. A spring
is drawn as key frames sampled from it, so composition still moves the cards by itself.

## Usage

### Mouse

- The card under the cursor leans toward it by `lean` degrees, and the card and window under
  it are selected.
- A click picks the window under it, else the card. A click off every card closes without a
  pick.
- The wheel selects the next or previous card.
- Dragging a window off its card and dropping it on another moves it to that workspace, beside
  the window under the cursor, as dropping it on the desktop would put it. Dropped on its own
  card, it moves there. A workspace not active yet (the **+** card) just takes it. Dropped off
  every card, it stays where it was.

### Selection

Each window shows its border as the WM's border overlay draws it (`window_effects`), scaled
with the card: the selected window the focused window's border, the others the border they have
unfocused (urgent or other). The cards not selected on the selection's screen dim a little.
On close, the marks go but the border of the window focused then, so the zoom lands on the
desktop as it looks. A fullscreen window's border is left out with
`hide_border_on_fullscreen`, or drawn `inside` (`border_position`), as on the desktop.

### Keyboard

- Arrows: the card that way, in rows for `grid` and `curve`, along the row or ring otherwise.
  Past a screen's left or right edge, the monitor beside. Where windows are spread, the nearest
  window that way first (`expose::beside`), with `arrow_keys: windows`.
- `Enter`: the selected window, else the selected workspace.
- `Alt` + a digit: that workspace (`0` is `10`), also one inactive in the config with no card.
- `Escape`: clears the search, else closes without a pick.
- `F2`: the settings panel.

Typed characters go to the search; `Alt` makes digits commands, as the sample config's
workspace keybindings.

### Your own keybindings

The WM's keyboard hook takes every key press that matches a keybinding before any window sees
it, the overview's included. While the overview is open (`wm/src/overview/mod.rs`,
`route_keybinding`):

- `toggle-overview`, `shell-exec` and `wm-*` run as usual; `wm-enable-binding-mode` is
  dropped, as its keybindings are often bare keys the search needs.
- `focus --workspace`, `move --workspace`, their `--special-workspace` forms, `focus
  --next-workspace` and the like, and `close` go to the overview as `OverviewInput`s, acting on
  its selection.
- Every other keybinding runs on what is picked: the WM focuses the overview's pick right
  before running it, then tells the overview to follow its focus (`OverviewInput::FollowFocus`).
  It focuses the pick only then, not as it changes: following the cursor across windows would
  otherwise switch workspaces behind the overview at every move.

### Search

Typing searches every window's title and app name, each word of the query matching somewhere,
and the workspaces' names. Misses go grey and fade on their cards, which stay where they are;
the best match is selected. Minimized windows are found too, unless `windows.minimized` is
`hidden`: as `search` (default) has it, each is drawn on its card only while a search finds it,
as a tile with its app's icon and title over the other windows, where it is restored to
(`WindowVisual::set_found_only`); `always` draws them all the time. `Enter` or a click on one
restores it as it is focused. A box at the top of the screen with the selection shows the query
and the hit count. `Backspace` takes a character back, `Ctrl` + `Backspace` a word; the first
`Escape` clears the search. Hits have a ring (`search.hit_outline`) just inside their edge, its
thickness an expression of the card's and window's scales, so it is as thick on every card.
A miss fades by its card's `Real` too, so the others are back as a pick's zoom ends.
Finding nothing, the box shakes and says so, and no card gathers, as all would go. A stack's hidden tabs are searched
only where an exposé shows them.

### Settings panel

`F2` opens a panel on the screen with the selection, listing every setting of `overview.yaml`
in three groups (cards, the overview, its look), as `wm/src/overview/settings/catalogue.rs`
has them. `↑` `↓` select, `←` `→` change, `Enter` saves, `Backspace` puts one back, `F2` or
`Escape` closes it. Every change goes into the config the overview is drawn from, so it shows at
once. A setting doing nothing with the others as they are is dimmed with why.

With `overview.presets`, a `preset` row on top switches the preset shown (refused with unsaved
changes), and the panel then changes and saves into it, under `overview.presets.<name>`.
Presets are resolved when the config loads (`config_files::resolve_presets`): each is the
overview's own YAML with the preset's laid over it, read as an `OverviewConfig`, its unknown
keys noted with the rest. After a save, the presets are read again, so they follow the
overview's own settings as saved.

Saving rewrites only the changed settings' lines, in the file that sets them
(`config_edit.rs`), and only once sure that the files still read as when loaded and that they
then load as shown; otherwise it writes nothing and says why.

### Scrolling workspaces

A [scrolling](layouts.md#scrolling) workspace's card keeps its monitor's shape and shows its
whole strip, fitted inside. Zooming into it, the strip grows and slides until it matches the
monitor at full size, ending on where the WM scrolled it to: a pick re-syncs the overview with
the frame after the pick, so the zoom lands on the picked window in view. Zooming out of one
does the reverse.

### Focus

- Closing without a pick gives focus back to the window that had it.
- The focused monitor's window takes the foreground while open, so keys go to the overview; if
  Windows refuses, the overview closes rather than stay up while keys go elsewhere. Another
  window taking the foreground (a click on it, the taskbar) closes it too.
- Focus follows cursor is paused while it's open.

## Config

Every option is in [the config docs](../config/Overview.md). The sample config sets the
defaults: [`overview.yaml`](../../resources/assets/sample-config/overview.yaml).

## How it works

The WM builds an `OverviewFrame` (`wm/src/overview/frame.rs`): a screen per monitor, a card per
workspace with its windows where the layout puts them, the style, and the settings panel's
contents. It sends a new one whenever its state changes while open. The overview
(`wm-platform/src/overview/`, `NativeOverview`) runs on a thread of its own and sends back
`OverviewAction`s (picks, drops, closes), which the WM carries out through its regular commands.
The thread only reacts to messages, input and frames; nothing is stepped per frame. See
[ADR-0004](../agents/adr/0004-overview-v2-built-beside-the-classic-one.md).

- **One composition tree per screen.** Each monitor has a full-screen, topmost window with a
  `Windows.UI.Composition` `DesktopWindowTarget`. Visuals are placed by `TransformMatrix` alone,
  so 3D turns pivot where intended.
- **The compositor runs every motion.** Each card's pose (position, scale, turn, lean) lives in
  a property set, driven by natural-motion and expression animations and retargeted on input.
  A face's content is placed by an expression too, lerping between the strip fitted in the card
  and the monitor's real view, for scrolling workspaces.
- **Live windows.** Each window shows a `Windows.Graphics.Capture` capture of it, shared by
  every card showing it. Captures start on the capture thread without the open waiting for
  them; each window fades in as its first frame lands. One that fails tells the overview, which
  redraws without it. Captures keep running 3 seconds after a close, so a quick reopen shows
  them at once, then stop. Captures are made and closed only on the capture thread: doing so
  on the composition thread lets COM's re-entrant wait get the process killed.
- **Instant open.** The card zoomed out of shows DWM thumbnails of its windows at their real
  places until their captures land, so the first frame needs no capture.
- **Bent cards** (`curve`, `carousel`) are 12 strips, each holding its own copy of the card's
  face (wallpaper, windows, borders) clipped to its slice and turned about the upright axis
  only, all sharing the same captures: a bent card draws as much as a flat one. Each strip
  spans the straight line between its two ends on the arc, and its clip reaches 0.75 px under
  its neighbours, so the antialiased edges fall on the card rather than on what's behind.
  Hit-testing goes through the same strip math as the drawing.
- **One hop per card.** A card's faces and strips are built in a single call onto the
  composition thread.
- **Text** (names, the search box, the settings panel) is laid out by DirectWrite and drawn
  into composition surfaces.

The debug log has one line per open, e.g. `The overview opened, session 12, in 8.4 ms.`, and a
warning when something fails: opening, updating, or taking the foreground.
