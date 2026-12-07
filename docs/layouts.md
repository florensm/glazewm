# Layouts

Each workspace places its tiling windows with a layout. Floating, fullscreen and minimized windows
aren't affected.

| Layout | New windows |
| --- | --- |
| `split` (default) | Tile next to the focused window, in the direction `toggle-tiling-direction` sets. |
| `dwindle` | Take half of the focused window, along its longer side, on the side the cursor is on. |
| `scrolling` | Open as a new column right of the focused one, on a strip that scrolls sideways. |

```yaml
general:
  default_layout: "dwindle"   # For workspaces that don't set their own.

workspaces:
  - name: "1"
  - name: "2"
    layout: "scrolling"
```

`set-layout <layout>` switches the focused workspace's layout at runtime. Its windows keep their
place in the tree; switching to or from `scrolling` resets their widths to `default_column_width`.
A layout picked this way survives reloads, unless that workspace's `layout` changed.

Options: [default layout](config/Workspaces.md#default-layout),
[scrolling layout](config/Workspaces.md#scrolling-layout),
[scroll animation](config/Animations.md#scroll).

## Scrolling

A column is one window, windows stacked top to bottom, or a [stack](stacks.md) of tabs.

- `focus --direction left/right` goes to the next column, `up/down` to the next window in a
  column. Past the strip's end, focus goes on to the monitor that way.
- `move --direction left/right` moves the whole column along the strip, and past its end onto the
  monitor that way. `up/down` moves the window within its column.
- Drop a window on the top or bottom half of a column to join it, or between columns for a new
  column.
- Resizing a column only changes its own width; the others slide along.
- `toggle-tiling-direction` does nothing: columns always run left to right.

| Command | Key | Does |
| --- | --- | --- |
| `consume-or-expel-window --direction left\|right` | `alt+[` / `alt+]` | Move the window into the column on that side. If it shares its column, move it out into a new column instead. |
| `consume-window-into-column` | | Pull the top window of the column to the right into this one. |
| `expel-window-from-column` | | Move the column's bottom window out into a new column to the right. |
| `swap-window --direction left\|right` | | Swap the window with the one on that side, sizes included. |
| `cycle-column-width [--back]` | `alt+c` | Step the column through `preset_column_widths`. |
| `cycle-window-height [--back]` | `alt+shift+c` | Step the window through `preset_window_heights`. |
| `reset-window-height` | | Give the window an equal share of its column again. |
| `maximize-column` | `alt+z` | Make the column as wide as the workspace, or back. |
| `expand-column-to-available-width` | `alt+shift+z` | Widen the column to fill the room the columns on screen leave. |
| `center-column` | `alt+x` | Scroll the column to the middle. |
| `center-visible-columns` | `alt+shift+x` | Scroll the columns on screen to the middle, together. |
| `toggle-column-tabbed-display` | `alt+b` | Show the column's windows as tabs, or stacked again. |
| `set-column-display normal\|tabbed` | | The same, one way or the other. |
| `focus --first-column`, `--last-column`, `--column <n>` | `alt+home` / `alt+end` | Go to that column. |
| `focus --next-column`, `--prev-column` | | Next / previous column, wrapping around. |
| `focus --window-in-column <n>`, `--column-top`, `--column-bottom` | | Go to that window of the column. |
| `move --first-column`, `--last-column`, `--column <n>` | `alt+shift+home` / `alt+shift+end` | Move the column there. |

### The view

- Focusing a column scrolls the strip just far enough to show it, or centers it
  (`center_focused_column`).
- Otherwise the view stays put: columns opening, closing or resizing beside the focused one move,
  and it doesn't. When the focused column closes, the one to its right takes its place.
- Clicking a column partly off screen focuses it and scrolls it in. The click doesn't reach the
  app, unless `click_to_scroll` is `false`.
- A column reaching onto another monitor is shown there as a click-through preview.
- `struts` keep room free at the sides, so the next column always peeks out.
- With `focus_follows_cursor`, hovering a column partly off screen scrolls to it, as far as
  `focus_follows_cursor_max_scroll` allows.
- `alt` + the sideways wheel (or `alt+shift+wheel`) moves focus along the strip; add `ctrl` to
  take the window along. See [mouse wheel](config/Keybindings.md#mouse-wheel).

## Dragging windows

Dragging a tiling window's border moves only that edge: the neighbour on that side gives or takes
the room. While a tiling window is dragged, a highlight shows where it lands
([drop indicator](config/General.md#drop-indicator)). [Grab and move](grab-and-move.md) does the
same from anywhere on the window.

---

Every detail, and how it's built: [full reference](internals/layouts.md).
