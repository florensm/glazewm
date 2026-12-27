# Layouts

The full reference, for working on the WM: every behaviour, edge case and how it's built.
To use the feature, read the [short guide](../layouts.md).

Each workspace arranges its tiling windows with a layout. Floating,
fullscreen and minimized windows are not affected.

| Layout | Behaviour |
| --- | --- |
| `split` (default) | New windows tile next to the focused one. Splits are made by hand with `toggle-tiling-direction`. |
| `dwindle` | Each new window halves the focused window along its longer side, taking the half the cursor is in (the right/bottom half when the cursor is elsewhere). |
| `scrolling` | Windows are columns on a strip that scrolls sideways to keep the focused column on screen. |

## Config

Options: [default layout](../config/Workspaces.md#default-layout),
[scrolling layout](../config/Workspaces.md#scrolling-layout),
[scroll animation](../config/Animations.md#scroll).

`set-layout <layout>` changes the focused workspace's layout at runtime.
The window tree is kept: `dwindle` only changes where new windows go, and
switching to or from `scrolling` resets the widths of the workspace's
top-level windows (to `default_column_width`, so with `"window"` switching to
`scrolling` keeps them as wide as they were). A reload re-applies a workspace's `layout` only when
that entry changed, so a layout picked with `set-layout` survives
unrelated reloads.

## Scrolling

A column is a window, windows stacked one above the other, or a stack of
tabs. New windows open as a column right of the focused one.

- `focus --direction left/right` goes to the column beside the focused
  one, to the window in it that last had focus; `up/down` goes between
  the windows of a column, or its tabs. Past either end, focus goes on to
  the monitor that way.
- `move --direction left/right` moves the whole focused column along the
  strip, and past either end onto the monitor that way. `up/down` moves
  the window within its column, or its tab within its stack.
- A window dropped on the strip becomes a column of its own, beside the
  column under the cursor, on the nearer side. To join that column
  instead, drop it on the top or bottom third of one of its windows,
  within the middle third of the column's width: it goes above or below
  that window (see [dragging windows](#dragging-windows)).
- Resizing a column's width (`resize --width`, `size --width`) leaves the
  other columns alone. Dragging its left edge resizes it leftwards,
  keeping its right edge in place. A resize with the mouse
  (`grab_and_move`, see [grab-and-move.md](grab-and-move.md)) carries on
  past the screen's edge, up to the view's width, scrolling the view to
  keep the dragged edge on screen.
- A column is never narrower than the apps of its windows allow (Windows
  only). Its width stays as set, for when they allow it again.
- `toggle-tiling-direction` and `set-tiling-direction` do nothing: columns
  always run left to right, and the windows of a column top to bottom.

| Command | Behaviour |
| --- | --- |
| `consume-or-expel-window --direction left\|right` | Move the focused window into the column on that side, as its last window; when it shares its column, move it out into a new column on that side instead, as wide as its old one. |
| `consume-window-into-column` | Move the top window of the column right of the focused one into it, as its last window. |
| `expel-window-from-column` | Move the bottom window of the focused column into a new column right of it. |
| `swap-window --direction left\|right` | Swap the focused window with the window that last had focus in the column on that side; each takes the other's place and size. |
| `cycle-column-width [--back]` | Step the focused column through `preset_column_widths`, wrapping around: from where it was last set, else to the first preset wider than it (with `--back`, the last narrower). |
| `cycle-window-height [--back]` | The same for the focused window's height within its column, with `preset_window_heights`. |
| `reset-window-height` | Give the focused window an equal share of its column's height again. |
| `maximize-column` | Make the focused column as wide as the workspace, or back to its width before. |
| `expand-column-to-available-width` | Widen the focused column to fill the room the columns fully on screen leave, and show them all. |
| `center-column` | Scroll the focused column to the middle, once. |
| `center-visible-columns` | Scroll the columns fully on screen to the middle, together. |
| `toggle-column-tabbed-display` | Show the focused column's windows as the tabs of a stack, or stacked one above the other again. |
| `set-column-display normal\|tabbed` | Show them one way or the other. |
| `focus --first-column`, `--last-column`, `--column <n>` | Go to the first, last or nth column, to the window in it that last had focus. |
| `focus --next-column`, `--prev-column` | Go to the column right or left of the focused one, wrapping around at the strip's ends. |
| `focus --window-in-column <n>`, `--column-top`, `--column-bottom` | Go to the nth, top or bottom window of the focused column. |
| `move --first-column`, `--last-column`, `--column <n>` | Move the focused column to the start, end or nth place of the strip. |

`cycle-column-width` and `cycle-window-height` also go by
`switch-preset-column-width` and `switch-preset-window-height`.

With `default_column_display: "tabbed"`, a window joining a column of a
single window by `consume-or-expel-window` or `consume-window-into-column`
makes the two the tabs of a stack, rather than stacking them.

The view follows focus:

- Focusing a column, by keyboard or by clicking a column partly off
  screen, scrolls the strip just far enough to show it whole, or centers
  it as `center_focused_column` says. Changing the focused column's width
  scrolls it back into view the same way.
- Otherwise the view stays put relative to the focused column: columns
  opening, closing or resizing beside it move the others, not it. When the
  focused column closes, the one right of it slides into its place and
  takes focus (past the strip's end, the one left of it). A column opened
  and closed again before focus moves on gives focus back to the column it
  was opened from, which returns to where it was.
- Columns past a monitor edge with no other monitor behind it keep their
  real window and simply run off screen, so they stay live and slide back
  in smoothly. Where a column would reach onto another monitor, it is
  hidden and its visible part is shown as a click-through preview
  instead; clicking it focuses the column.
- With `struts`, columns are fitted between them rather than to the
  workspace's edges: the column beside the one scrolled to an edge always peeks out over the
  strut, less the gap, so there is always something to click on. Column
  widths are percentages of the room between the struts, and the strip's
  first and last columns sit a strut in from the edge too.
- The overview shows a scrolling workspace's whole strip in its card, and
  zooming into it ends on where the workspace scrolls to (see
  [the overview](./overview.md#scrolling-workspaces)).
- Clicking a column partly off screen focuses it and scrolls it into
  view, without the click reaching its window, so it can't select text
  or press a button as the column slides in. Set `click_to_scroll` to
  `false` to let the click through.
- A click on a column while the strip is moving focuses the column
  drawn under the cursor, and the strip heads to it. The click doesn't reach the app: mid-move
  a column is a stand-in, its real window hidden. The same goes for a
  window sliding in with a workspace switch; one sliding out ignores the
  click. Floating windows over the strip keep their clicks.
- With `focus_follows_cursor`, hovering a column partly off screen
  focuses and scrolls to it, unless `focus_follows_cursor_max_scroll`
  limits how far that may scroll.
- Keybindings can step along the strip with the mouse wheel (see
  [mouse wheel](../config/Keybindings.md#mouse-wheel)); the sample config binds
  alt+shift+wheel and the horizontal wheel to `focus --direction`.

## Dragging windows

Dragging a tiling window's border moves only that edge: the boundary with
the neighbour on that side, which alone gives or takes the room (in a
scrolling layout, the column just gets wider or narrower). Windows placed
by the mouse land at once, without animations, and so do the windows
around them. `grab_and_move` does the same from anywhere on a window
([grab-and-move.md](grab-and-move.md)).

While a tiling window is dragged, a highlight shows where it lands if
dropped: the very place and size it gets there, with the windows around it
having made room and a scrolling layout's view having moved to show it. It
is in front of every window, the dragged one included, and glides from one
spot to the next as the cursor moves. The windows it goes over are blurred,
but not the dragged one: the blur is a window of its own right behind that.
Options: [on or off](../config/General.md#drop-indicator),
[look](../config/Window-Effects.md#drop-indicator) and
[motion](../config/Animations.md#drop-indicator).

In `split` and `dwindle`, it goes by where the cursor is on the window (or
stack) under it, or else the nearest one:

| Cursor | Drops it |
| --- | --- |
| On an outer third, along the direction the windows there run in: left or right for windows side by side | Beside that window, all of its siblings making room. |
| On the middle third | Into that window's own place, which the two then share: above or below it for windows side by side, left or right of it for windows top to bottom. |
| Within 40px (more on scaled monitors) of an edge that the window has in common with those around it | Beside them all, e.g. next to a whole split; nearest the edge, along that whole side of the workspace. For the top edge, above it instead: dragged by its title bar, a window has the cursor just below the top edges it passes. |
| On an empty workspace | Onto all of it. |

In every layout:

- Over a stack's tab bar, any dragged window joins the stack, which the
  highlight covers. A floating one can only be dropped into the layout
  this way.
- Dropped within 40px (more on scaled monitors) of where it was, a window
  goes back to its place, with every size as it was, and so it does on
  `escape`.
