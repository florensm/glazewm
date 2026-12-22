# Plan: overview v2

A new overview, built next to the current one, on `tryout/overview-v2`. Read this whole file
before starting; it is written for a fresh session with none of the earlier conversation.

## Why

The current overview (`wm-platform/src/overview/`, ~26.6k lines, plus ~4.6k in
`wm/src/overview/`) was designed around DWM thumbnails: rectangles that can only be moved,
scaled and clipped, placed one by one from the overview's own thread every frame. Its springs,
pacing, frame budgets and per-frame placement exist to make that smooth. ADR-0003 swapped
captured windows in underneath, but the structure stayed, and it shows:

- On the work laptop (Intel UHD), frames took 18–23 ms of overview-thread work during the
  zoom, so it drops frames throughout. Cold opens took 0.4–1.4 s to the first frame.
- Layout modes interact oddly (a `grid` with `windows: spread` lifts the workspace over the
  whole grid; searching in a grid lifts it again).

The `shared-thumbnail` prototype (private repo `florensm/shared-thumbnail`, `src/overview/`,
3.3k lines) showed the alternative: every window a live capture in one composition tree, every
move an animation the compositor runs itself. Measured there: 0.07–0.25 ms of the program's own
work per frame, no missed frames at 144 Hz, ~11–18 MB of GPU memory per captured window while
open. The user called it "really really awesome"; the curved style "looks sick".

## Goal

An overview that feels built into Windows: every motion smooth on the laptop's Intel UHD, opens
on the next frame, a hyprexpo-like grid of live workspaces with zoom in and out, hover tilt in
3D, search, and room for 3D layouts. Much less code than today: target 8–12k lines in total.

## Decisions already made

- **Built next to the old overview**, not by rewriting it in place. A config setting picks
  which one opens; the old one stays working until v2 covers what the user uses, then it is
  deleted in one change.
- **Windows are live captures** (Windows.Graphics.Capture), as ADR-0003 already allows. No
  undocumented APIs: `DwmpCreateSharedThumbnailVisual` fails on Windows 11 25H2 (all 64 call
  variants tried in the prototype) and stays out.
- **Instant open:** the first moments of the open zoom show DWM thumbnails at the windows'
  real places (flat moves and scales only, which thumbnails can do); each window's capture takes
  over at the same spot when its first frame lands (60–150 ms, inside the zoom). Captures run
  only while the overview is open, plus a few seconds after closing so a quick reopen is
  instant. No always-on capture.
- **Search dims in place:** in the grid, misses go grey and fade on their cards; the grid
  doesn't rearrange. The shelf search may come back later as its own layout.
- **The grid is the first layout.** 3D layouts (curve, carousel, coverflow, ...) follow, as
  layouts of the same overview.

## Architecture

### Drawing: Windows.UI.Composition

GlazeWM already draws with Windows.UI.Composition (`platform_impl/windows/composition.rs`,
`overview_visuals.rs`); the prototype used DirectComposition. Stay with Windows.UI.Composition:
captures already draw into its `CompositionDrawingSurface`s, and it has what the prototype
lacked:

- **Natural motion animations** (`Vector3NaturalMotionAnimation`, scalar springs): retargeting
  mid-move keeps position and velocity, which the prototype rebuilt by hand in `tween.rs`.
- **Expression animations**: a card's `TransformMatrix` can follow animated scalars in a
  property set (position, scale, tilt), so 3D poses animate without per-frame work.
- **Effects** for grey, dim and blur on search misses (`CompositionEffectFactory`); see how
  `wallpaper_surface.rs` already uses them.

Rules learned the hard way (see the commits on `tryout/overview-capture`):

- Capture objects are made and closed only on the capture thread in `window_capture.rs`
  (multithreaded apartment, free-threaded pools). Never call capture classes from the
  composition thread: COM's cross-apartment wait dispatches its queue re-entrantly and
  `CoreMessaging` kills the process (`0xe0464645`). Reuse `WindowCapture` as it is.
- Composition objects are agile; setting their properties from the overview thread is fine.
  Creating them goes through `with_composition_thread`.
- A visual is placed by `TransformMatrix` alone (no `Offset`), so 3D turns pivot where intended.
- One `DesktopWindowTarget` per screen window, topmost, `WS_EX_NOREDIRECTIONBITMAP`.

### Threads

Keep today's split: the overview runs on its own thread with a message loop (input, screen
windows); the WM thread builds `OverviewFrame`s and carries out `OverviewAction`s. The overview
thread only reacts to input and frames; it does no per-frame animation stepping. A tick runs only
for input-driven motion (e.g. hover tilt following the mouse), and even that should be a
compositor animation retargeted on mouse move, not stepped.

### Contract with the WM

Reuse the current contract so `wm` barely changes:

- `wm-platform/src/overview/model.rs`: `OverviewFrame`, `OverviewScreen`, `OverviewAction`,
  `OverviewInput`, `OverviewPick`.
- `wm/src/overview/frame.rs` builds frames; `actions.rs` carries out picks.
- `NativeOverview::{create, update, hide_on, hide}` is the surface. Give v2 the same API
  (`NativeOverviewV2` or a trait), and let `wm/src/overview/mod.rs` pick one by config.

Fields of the frame that only the old layouts need are ignored by v2, not removed, until the old
overview is deleted.

### Module layout

New, under `packages/wm-platform/src/overview_v2/` (one concern per file, each small):

- `mod.rs`: `NativeOverviewV2`, thread, message loop, frame updates.
- `screen.rs`: one monitor's window, visual tree root, backdrop.
- `card.rs`: one workspace card (its windows as capture visuals, clip, corner, label).
- `window_visual.rs`: one window's visual; thumbnail-first, capture once ready.
- `layout/`: `grid.rs` first; later one file per 3D layout. Pure math, unit-tested.
- `motion.rs`: building natural-motion and expression animations, retargeting.
- `input.rs`: keys, mouse, picking, hit-testing (pure, against layout math, unit-tested).
- `search.rs`: matching and the dim/grey state.

Port the prototype's pure pieces (`math.rs` 4×4 matrices, `layout.rs` poses, hit-testing),
not its DirectComposition code.

## Phases

Each phase ends with a commit on `tryout/overview-v2`, a test build cut from it, and the user
running it. The WM must never crash; check `errors.log` and Event Viewer after each.

1. **Skeleton and switch.** (Done.) `overview.engine: "classic" | "v2"` config (default `classic`),
   parsed in `wm-common/src/parsed_config.rs`, documented in `docs/config/Overview.md`.
   `NativeOverviewV2` opens a full-screen, see-through window per monitor and closes on Esc
   or the toggle key. ADR-0004 recording this plan's decisions.
2. **Static grid.** (Done.) Every workspace of each monitor as a card in a grid (auto columns, as in the
   current `grid` layout's math; `grid_columns` override), windows as captures at their places
   inside the card, rounded clip, workspace name under the card, wallpaper backdrop dimmed.
3. **Zoom in and out.** (Done.) Opening: the current workspace zooms from full screen into its cell;
   the others fade and scale in. Closing: the picked card zooms to full screen, then the real
   desktop shows. Compositor animations only; measure work per frame with the existing
   `perf` profiler on the desktop PC (never set `GLAZEWM_PERF` on the laptop).
4. **Instant open.** (Done.) DWM thumbnails (`dwm_thumbnail.rs`) for the first moments, swapped for
   captures as their first frames land; captures kept a few seconds after closing.
5. **Picking.** (Done.) Arrows, wheel, mouse hover and click, Enter, digit keys, Esc; sends
   `OverviewAction`s. Hover tilt toward the cursor (the `lean` setting).
6. **Search.** (Done.) Typing filters by title and app; misses grey and dim on their cards; Enter
   picks the best match. A search box drawn on screen.
7. **Dragging.** (Done.) Drag a window to another card: `MoveWindow` / `PlaceWindow`.
8. **Multi-monitor and settings.** (Done.) One screen per monitor; the `F2` settings panel for v2's
   settings (`wm/src/overview/settings/`).
9. **3D layouts.** (Done: `curve`, `carousel`, `coverflow`; a bent card is 12 strips, each a copy of its
   face cut to its slice and spanning the chord between its ends on the arc, sharing every brush;
   a `CompositionVisualSurface` drawing the face once was tried and lagged on integrated graphics.) Curve first (bent cards: a card drawn as ~12 vertical strips of the same
   capture, each turned a little more, as in the prototype; each strip must turn about the
   vertical axis only, the bug the prototype hit), then carousel, coverflow, others.
10. **Retire the old overview.** (Done.) v2 moved into `overview/` as the only overview
    (`NativeOverview`); the old one, `overview.engine`, `overview.layouts`, the classic
    settings and `toggle-overview --layout` are gone, and v2's settings sit straight under
    `overview:`. Before it, scrolling workspaces got the strip zoom: a card keeps its monitor's
    shape, and zooming in grows the strip to the monitor's real view.

## Measuring "smooth"

Log per open: time from keypress to first frame, and per animation: frames shown, missed
frames, and the overview thread's own work per frame (the "visuals placed" debug line on
`tryout/overview-capture` is the pattern). Targets on the laptop: first frame within one refresh
of the keypress, no missed frames during zooms, overview-thread work under 1 ms per frame.

## Working agreements

- Commit as `florensm`
  (`git -c user.name=florensm -c user.email=52450422+florensm@users.noreply.github.com`),
  with the session trailers. No model names in commits. No PRs unless asked.
- Develop on `tryout/overview-v2`; cut `test/overview-v2` from it for the laptop (strip list in
  `CLAUDE.md`; currently nothing to strip). Never develop on the test branch.
- Every new Windows API goes in the commit message for the test build, so a Defender
  quarantine can be traced. Avoid undocumented APIs.
- The cloud session can only build and lint for Windows
  (`cargo clippy -p wm-platform -p wm --tests --target x86_64-pc-windows-msvc`); tests and the
  WM itself run on the user's machines. Say so in every report.
- If the WM crashes: the user has WER LocalDumps on (`C:\dumps`); ask for the `.dmp` and the
  matching `glazewm.pdb`, then read it with `minidump-stackwalk` and `dump_syms` locally (no
  symbol server).

## References

- Prototype: `florensm/shared-thumbnail`, `src/overview/` (layouts, math, tween, card) and
  `src/capture.rs`.
- Capture, fixed for threading: `wm-platform/src/platform_impl/windows/window_capture.rs`.
- ADRs: `docs/agents/adr/0001` (superseded), `0002`, `0003`.
- Docs: [screen capture](https://learn.microsoft.com/en-us/windows/uwp/audio-video-camera/screen-capture),
  [composition animations](https://learn.microsoft.com/en-us/windows/uwp/composition/composition-animation),
  [natural motion](https://learn.microsoft.com/en-us/windows/uwp/composition/natural-animations),
  [expression animations](https://learn.microsoft.com/en-us/windows/uwp/composition/relation-animations),
  [composition effects](https://learn.microsoft.com/en-us/windows/uwp/composition/composition-effects),
  [hyprexpo](https://github.com/hyprwm/hyprland-plugins/tree/main/hyprexpo).
