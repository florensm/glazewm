# ADR-0002: Turned window transitions draw from window captures

**Status:** accepted, 2026-12-16. Supersedes ADR-0001's ban on
`Windows.Graphics.Capture` in laptop builds, for window transitions only.

## Decision

The `flip`, `door` and `spin` styles of `window_open`, `window_close` and
`window_minimize` draw the window from a live `Windows.Graphics.Capture`
capture, on a composition sprite turned by a 4x4 matrix
(`TurnedStandIn`). Every build carries it, test builds included. Every
other animation still draws with DWM thumbnails; the overview draws from
captures too, since [ADR-0003](0003-overview-draws-from-captures.md).

## Why

- **Thumbnails can't turn.** They are axis-aligned rectangles: no
  rotation or perspective.
- **Tested on the laptop.** A standalone program
  (`florensm/shared-thumbnail`, `--capture`) captured windows into
  composition there, unflagged: Defender only logged its generic
  `AsrUntrustedExecutableAudited` audit event for a new unsigned file.
- **Little new.** It reuses the composition thread, its Direct3D/Direct2D
  device and its dispatcher queue, which delivers frames to that thread.
  New Windows APIs: `IGraphicsCaptureItemInterop::CreateForWindow`, the
  capture frame pool and session, and
  `CreateDirect3D11DeviceFromDXGIDevice`.
- **Opt-in at runtime.** No capture starts unless a turned style is
  configured, and each lasts one transition.

## What it costs

- **A late start.** A capture's first frame comes a few compositions in,
  so a turned open shows, and a turned close starts, that much later. A
  frame that hasn't come in 150 ms plays the transition as a fade.
- **Defender risk.** The full WM binary with capture compiled in has not
  been scanned yet: "keyboard hook plus screen capture" is the profile
  ADR-0001 warns about. A `Bearfoos` verdict on a test build reverts
  this decision; the capture then moves to a separate helper program.

## Revisit when

Defender flags a build with it, or capture is wanted for the overview.
