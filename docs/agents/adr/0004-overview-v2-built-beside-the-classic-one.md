# ADR-0004: Overview v2 is built beside the classic overview

**Status:** accepted, 2026-12-17; carried out the same day: v2 is the only overview, in
`wm-platform/src/overview/` as `NativeOverview`, and the classic one is deleted. Builds on
[ADR-0003](0003-overview-draws-from-captures.md); the plan is
[overview-v2](../plans/overview-v2.md).

## Decision

A new overview (`wm-platform/src/overview_v2/`, `NativeOverviewV2`) is built next to the
classic one, not by rewriting it in place. `overview.engine: classic | v2` picks which opens
(default `classic`). Both keep the WM's contract: `OverviewFrame` in, `OverviewAction` out, so
`wm/src/overview/` only picks a runtime (`native.rs`). Once v2 covers what the classic overview
is used for, v2 becomes the default and the classic overview, its config, docs and tests are
deleted in one change.

How v2 is built:

- **Every window a live capture**, in one `Windows.UI.Composition` tree per screen (one
  `DesktopWindowTarget` per screen window, topmost, `WS_EX_NOREDIRECTIONBITMAP`). Visuals are
  placed by `TransformMatrix` alone, so 3D turns pivot where intended.
- **The compositor runs every motion**: natural-motion and expression animations, retargeted
  on input. The overview's thread only reacts to input and frames; nothing is stepped per
  frame.
- **Instant open**: DWM thumbnails at the windows' real places for the first moments of the
  zoom, each swapped for its capture when the capture's first frame lands. Captures run only
  while open, plus a few seconds after closing.
- **Captures stay on the capture thread** (`window_capture.rs`): never made or closed from the
  composition thread, where COM's re-entrant wait gets the process killed (`0xe0464645`).
- **No undocumented APIs.** `DwmpCreateSharedThumbnailVisual` fails on Windows 11 25H2 and
  stays out.
- **Search dims in place**: misses grey and fade on their cards; the grid doesn't rearrange.
- **The grid is the first layout**; 3D layouts (curve, carousel, coverflow) follow as layouts
  of the same overview.

## Why

- **Too slow on the laptop.** The classic overview places DWM-thumbnail-shaped visuals one by
  one from its own thread every frame: 18–23 ms a frame of that thread's work on the laptop's
  Intel UHD during the zoom, and 0.4–1.4 s to the first frame on a cold open.
- **Tested.** `florensm/shared-thumbnail`'s overview, built this way, took 0.07–0.25 ms of its
  own work a frame, with no missed frames at 144 Hz.
- **Too much to rewrite in place.** ~31k lines whose springs, pacing and frame budgets exist
  for per-frame placement, and whose layout modes interact oddly. Target for v2: 8–12k lines.
- **Safe to try.** The classic overview stays the default and keeps working while v2 grows.

## What it costs

- **Two overviews for a while**, sharing the model and the WM's side.
- **Memory**, as ADR-0003: ~11–18 MB of GPU memory a captured window while open.

## Revisit when

v2 can't reach the targets (first frame within one refresh, no missed frames during zooms,
under 1 ms of the overview thread's work a frame on the laptop), or Defender flags a build
with it.
