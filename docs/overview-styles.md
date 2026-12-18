# Overview styles

Ready-made [`custom_layout`](config/Overview.md#custom-layout)s. Put one under `overview:` in
`overview.yaml` with `layout: "custom"`:

```yaml
overview:
  layout: "custom"
  custom_layout:
    # One of the layouts below.
```

Sizes are parts of the screen, so each fits any monitor. [`card_scale`](config/Overview.md#card-scale)
grows or shrinks any of them. Those marked *fixed* don't move as the selection changes
(`follow_selection: false`).

## Rows and grids

A grid of 4 columns, *fixed*. `repeat: 4` repeats the 4 steps of a row: three to the right, one
back to the start of the next row. Fits 12 workspaces; for more, shrink `card_size` and the
steps.

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.2, 0.22]
  shown: 64
  repeat: 4
  front: { x: -0.33, y: -0.3 }
  after:
    - { x: -0.11 }
    - { x: 0.11 }
    - { x: 0.33 }
    - { x: -0.33, y: -0.03 }
```

A curved wall: the grid, its outer columns turned toward you, *fixed*.

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.2, 0.22]
  shown: 64
  repeat: 4
  front: { x: -0.34, y: -0.3, z: 0.05, turn: 24 }
  after:
    - { x: -0.115, z: -0.03, turn: 8 }
    - { x: 0.115, turn: -8 }
    - { x: 0.34, z: 0.05, turn: -24 }
    - { x: -0.34, y: -0.03, turn: 24 }
```

A table: the grid laid back, as if on a desk, *fixed*.

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.2, 0.22]
  shown: 64
  repeat: 4
  front: { x: -0.33, y: -0.22, tilt: 45 }
  after:
    - { x: -0.11 }
    - { x: 0.11 }
    - { x: 0.33 }
    - { x: -0.33, y: 0.02 }
```

A wave: a row going up and down.

```yaml
custom_layout:
  card_size: [0.24, 0.3]
  repeat: 2
  shown: 3
  after:
    - { x: 0.2, y: -0.09, roll: -5, turn: -15 }
    - { x: 0.4, y: 0, roll: 0, turn: -15 }
```

Scattered photos on a table, each at its own angle.

```yaml
custom_layout:
  card_size: [0.3, 0.33]
  repeat: 3
  shown: 8
  front: { roll: -3 }
  after:
    - { x: 0.2, y: -0.12, roll: 6, z: -0.02 }
    - { x: 0.33, y: 0.14, roll: -5, z: -0.04 }
    - { x: 0.45, y: -0.04, roll: 3, z: -0.06 }
```

## Spotlights

A dock: the selected card large, its neighbours shrinking along the bottom.

```yaml
custom_layout:
  card_size: [0.3, 0.34]
  shown: 5
  front: { y: 0.12 }
  after:
    - { x: 0.22, y: 0.18, scale: 0.6 }
    - { x: 0.375, y: 0.22, scale: 0.42 }
    - { x: 0.5, scale: 0.36 }
```

A stage: the selected card large in the middle, the rest small in a row under it.

```yaml
custom_layout:
  card_size: [0.5, 0.5]
  shown: 6
  front: { y: -0.08 }
  after:
    - { x: 0.33, y: 0.3, scale: 0.3 }
    - { x: 0.42 }
```

Dominoes: the selected card standing, the rest falling back away from it.

```yaml
custom_layout:
  card_size: [0.24, 0.32]
  shown: 5
  after:
    - { x: 0.16, tilt: 35, z: -0.05 }
    - { x: 0.28, tilt: 55 }
```

## Decks

A deck, as `stack`, the cards gone past flying toward you.

```yaml
custom_layout:
  front: { y: -0.05 }
  after:
    - { x: 0.03, y: -0.09, z: -0.16, opacity: 0.88 }
  before:
    - { z: 0.16, opacity: 0 }
```

A tumbling deck: the cards behind lean left and right in turn, and those gone past fall away.

```yaml
custom_layout:
  card_size: [0.45, 0.5]
  repeat: 2
  front: { y: -0.03 }
  after:
    - { x: 0.025, y: -0.07, z: -0.14, roll: 4, opacity: 0.85 }
    - { x: 0.05, y: -0.14, z: -0.28, roll: -3, opacity: 0.7 }
  before:
    - { y: 0.4, roll: -20, opacity: 0 }
```

A swipe deck: the cards fan back to either side, turned and fading.

```yaml
custom_layout:
  card_size: [0.4, 0.45]
  shown: 4
  after:
    - { x: 0.08, y: -0.04, z: -0.12, turn: -25, tilt: 8, opacity: 0.9 }
```

Windows' cascade, *fixed*.

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.5, 0.5]
  front: { x: -0.18, y: -0.2 }
  after:
    - { x: -0.13, y: -0.13, z: -0.03 }
```

A staircase going down to the right, *fixed*.

```yaml
custom_layout:
  follow_selection: false
  card_size: [0.3, 0.3]
  front: { x: -0.3, y: -0.3, tilt: 25 }
  after:
    - { x: -0.15, y: -0.15, z: -0.05 }
```

## Arcs and rings

A hand of cards, swung about a point below the screen.

```yaml
custom_layout:
  card_size: [0.42, 0.5]
  swing_center: [0, 1.6]
  shown: 3
  front: { y: -0.05 }
  after:
    - { swing: 8, y: 0, z: -0.01 }
    - { swing: 16, z: -0.02 }
```

A spiral winding in round the screen's middle, after the selected card only.

```yaml
custom_layout:
  card_size: [0.3, 0.32]
  swing_center: [0, 0]
  shown: 8
  front: { y: -0.3 }
  after:
    - { swing: 50, y: -0.26, scale: 0.86, z: -0.02 }
  before:
    - { swing: -50, opacity: 0 }
```

A tunnel: each card further back, turned a little more, those gone past flying toward you.

```yaml
custom_layout:
  card_size: [0.4, 0.45]
  swing_center: [0, 0]
  shown: 7
  after:
    - { z: -0.35, swing: 25, opacity: 0.9 }
  before:
    - { z: 0.3, opacity: 0 }
```

A tipped ring, each card bent to it.

```yaml
custom_layout:
  card_size: [0.36, 0.42]
  shown: 3
  front: { tilt: 10, bend: -49 }
  after:
    - { orbit: 55 }
```

A glass carousel: a ring seen from a little above, the cards round the back showing through.

```yaml
custom_layout:
  card_size: [0.2, 0.26]
  orbit_radius: 0.35
  hide_backs: false
  shown: 3
  front: { tilt: 18, y: 0.05, bend: -33 }
  after:
    - { orbit: 45 }
```

A helix: a ring that climbs as it turns.

```yaml
custom_layout:
  card_size: [0.18, 0.24]
  orbit_radius: 0.4
  shown: 8
  front: { y: 0.2, tilt: 6, bend: -26 }
  after:
    - { orbit: 30, y: 0.13 }
  before:
    - { orbit: -30, y: 0.27 }
```

## Motion to go with them

Any layout takes the motion settings ([`transition`](config/Overview.md#transition),
[`easing`](config/Overview.md#easing), [`duration_ms`](config/Overview.md#duration)). Some that
suit:

| Feel | Settings |
| --- | --- |
| Springy, overshooting a little | `easing: [0.2, 1.3, 0.3, 1]`, `duration_ms: 450` |
| Quick and crisp | `easing: "snappy"`, `duration_ms: 250` |
| Slow and floaty, for rings and helixes | `easing: "gentle"`, `duration_ms: 700` |
| Bouncy, for decks and dominoes | `easing: [0.3, 1.6, 0.4, 0.9]`, `duration_ms: 550` |
