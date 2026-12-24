# Grab and move

Hold `alt` and drag anywhere on a window to move it, or right-drag to resize it. No need to aim
for the title bar or border. On by default; options are under
[grab and move](config/General.md#grab-and-move).

| Gesture | Does |
| --- | --- |
| `alt` + left-drag | Move the window, as a drag by its title bar would. |
| `alt` + right-drag | Resize it from the nearest edge or corner. |
| `escape` while dragging | Cancel and put everything back. |

```yaml
general:
  grab_and_move:
    modifier: "win"   # Hold win instead of alt.
    resize: false     # Leave right-drag to the app.
```

## Moving

A tiling window floats once it moves, a highlight shows where it lands, and dropping it tiles it
there ([where exactly](layouts.md#dragging-windows)). Drop it on a tab bar to join that stack, or on
another monitor. Dropped close to where it was, it goes back as it was. A stacked window takes its
stack along.

## Resizing

The edges you don't drag stay put.

- **Split and dwindle**: the neighbour on that side gives or takes the room.
- **Scrolling**: the column gets wider or narrower, and the others slide along.
- **Stacks**: the whole stack resizes.
- **Floating**: the window just resizes.

At the screen's edge, keep pushing the mouse to keep moving the edge. In a scrolling layout the
view scrolls along, up to a column as wide as the view.

A window never gets smaller than its app allows, and a column never narrower than 10% of the view.
A floating window keeps at least 250x140px, or its starting size if that was smaller.

## Not grabbed

The click reaches the window as usual when:

- the WM doesn't manage it (ignored by a window rule, or one of the WM's own windows);
- it's fullscreen, maximized or minimized;
- it belongs to an app run as administrator and the WM isn't;
- the WM is paused, or the overview is open.

## Good to know

- Windows placed by the mouse land at once, without animations.
- A grab ends with its button. It also ends, keeping what it did, if the window closes, another
  window takes the foreground, or the screen locks.
- Letting go of `alt` after a grab doesn't open the window's menu bar, nor `win` the Start menu.

---

Every detail, and how it's built: [full reference](features/grab-and-move.md).
