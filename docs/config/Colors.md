# Colors

Most color settings take one of three forms: a hex value, `accent`, or a color read from a
palette file. A few take hex only (see [Where each form works](#where-each-form-works)).

## Hex

`"#rrggbb"`, or `"#rrggbbaa"` with an alpha: `00` is fully transparent, `ff` fully opaque.
Always quote it, as `#` starts a comment in YAML.

```yaml
window_effects:
  focused_window:
    border:
      color: "#8dbcff"      # Opaque light blue.

stack:
  tab_inactive_background: "#00000000"  # Fully transparent.
```

## Accent

`"accent"` is the Windows accent color (Settings > Personalization > Colors). It follows the
setting: pick a new accent and borders take it the next time they are drawn, e.g. on the next
focus change. No reload needed.

```yaml
window_effects:
  focused_window:
    border:
      color: "accent"
```

## Palette file

Reads a color from a CSS file another program writes, so the WM shares its colors with a status
bar or a wallpaper-based theme (YASB, pywal, matugen, …). Give the file and the variable to read:

```yaml
window_effects:
  focused_window:
    border:
      color:
        file: "C:/Users/me/.config/yasb/yasb_colors.css"
        key: "--yasb-accent"
```

- `file`: full path to the file. Forward slashes work; `%USERPROFILE%` and `~` are not expanded.
- `key`: the variable's name, with its leading `--`.

The file only needs lines of the form `--name: value;`. Anything else in it is ignored. A value
can be `#rrggbb`, `#rrggbbaa` or `rgb(r, g, b)`:

```css
:root {
  --yasb-accent: rgb(171, 98, 25);
  --color4: #8dbcff;
  --glass: #ffffff40;
}
```

The WM checks the file's modified time whenever it draws the color, and reads the file again
when it changed. So when the other program regenerates it (a new wallpaper, a new theme), the
border picks up the new color on its next redraw, without a reload.

If the file can't be read, the key isn't in it, or its value isn't one of the forms above, the
color falls back to `#8cbeff` and the reason is logged.

### Examples

```yaml
# YASB: its accent on the focused window, a darker shade on the rest.
window_effects:
  focused_window:
    border:
      color: { file: "C:/Users/me/.config/yasb/yasb_colors.css", key: "--yasb-accent" }
  other_windows:
    border:
      color: { file: "C:/Users/me/.config/yasb/yasb_colors.css", key: "--yasb-accent-dark1" }
```

```yaml
# pywal: writes ~/.cache/wal/colors.css with --background, --foreground
# and --color0 to --color15.
window_effects:
  focused_window:
    border:
      color: { file: "C:/Users/me/.cache/wal/colors.css", key: "--color4" }
stack:
  tab_bar_background: { file: "C:/Users/me/.cache/wal/colors.css", key: "--background" }
  tab_text_color: { file: "C:/Users/me/.cache/wal/colors.css", key: "--foreground" }
```

```yaml
# A YAML anchor (&surface) names a value; an alias (*surface) reuses it.
# Both must be in the same file.
stack:
  tab_active_background: &surface { file: "C:/Users/me/theme/colors.css", key: "--surface" }
  tab_hover_background: *surface
```

## Where each form works

| Setting | Hex | `accent` | Palette file |
| --- | --- | --- | --- |
| `window_effects.*.border.color` | ✓ | ✓ | ✓ |
| `window_behavior.drop_indicator.color` | ✓ | ✓ | ✓ |
| `stack.tab_*` colors | ✓ | ✓ | ✓ |
| `overview.accent_color`, `overview.backdrop_frame.color` | ✓ | ✓ | ✓ |
| `window_effects.*.backdrop.tint` | ✓ | | |
| `animations.particles.color` | ✓ | | |
| `overview.backdrop_tint` and the other `overview.*_color` settings | ✓ | | |
