# ADR-0003: The overview draws from window captures

**Status:** accepted, 2026-12-16. Supersedes ADR-0001.

## Decision

The overview shows windows as live `Windows.Graphics.Capture` captures,
and its pictures (cards, labels, highlights, the search) as composition
surfaces, all on a topmost composition tree of each screen's window
(`overview::thumbnail`). No DWM thumbnail is left in the overview. Every
build carries it, test builds included.

## Why

- **3D.** DWM thumbnails draw over every composition visual of their
  window, axis-aligned: nothing turns, bends or shows over them. Visuals
  take any 4x4 matrix, so a hovered card can turn toward the cursor, and
  3D layouts can follow.
- **Tested.** `florensm/shared-thumbnail`'s `--overview` mode drew 8 to 11
  captured windows in 3D at 144 Hz with the thread's work under 0.3 ms a
  frame on average, other workspaces' cloaked windows included. Its
  `--capture` mode ran on the laptop unflagged.
- **Little new.** It reuses ADR-0002's capture (`WindowCapture`), the
  composition thread and its graphics device. No new Windows API beyond
  ADR-0002's.

## What it costs

- **A late start.** A capture's first frame came 57 to 94 ms in on
  average, 130 to 220 ms at worst. An open waits up to 200 ms for those
  of the windows it zooms out of; later ones fade in.
- **Memory.** About 11 to 18 MB a window while the overview is open (126
  MB for 11 windows), freed as it closes.
- **A frame behind.** A preview shows its window's content a refresh
  late; moving it is not delayed.
- **Defender risk.** As ADR-0002: a `Bearfoos` verdict on a test build
  moves capture to a separate helper program.

## Revisit when

Defender flags a build with it, or the open's wait is felt: keeping
captures of the shown workspace running while the overview is closed
would remove it, at the memory and the background capture that costs.
