<project_overview>
GlazeWM is a window manager for Windows, written in Rust.

Crate structure:

- **wm** (bin): Main application, which implements the core window management logic. Install path on Windows: `C:\Program Files\glzr.io\glazewm.exe`
- **wm-cli** (bin, lib): CLI for interacting with the main application. Added to `$PATH` by default. Install path on Windows: `C:\Program Files\glzr.io\cli\glazewm.exe`
- **wm-common** (lib): Shared types, utilities, and constants used across other crates.
- **wm-ipc-client** (lib): WebSocket client library for IPC with the main application.
- **wm-platform** (lib): Wrappers over Windows APIs; other crates do not call Windows APIs directly.
- **wm-watcher** (bin): Watchdog process ensuring proper cleanup when the main application exits. Install path on Windows: `C:\Program Files\glzr.io\glazewm-watcher.exe`

</project_overview>

<code_map>

Where things live. Animation terms (peek, stand-in, surrogate, hand-back, companion) are defined
in the glossary at the top of `wm/src/animation/mod.rs`. Feature docs (full reference) are in
`docs/features/`, short user guides in `docs/*.md`, and every config option in `docs/config/`
(published to the wiki).

`packages/wm/src/`:

- `wm.rs`, `main.rs`: event loop, dispatching platform events, IPC and animation ticks.
- `events/`: one handler per OS window event. `commands/`: WM commands, by subject.
- `commands/general/platform_sync/`: applying the WM's state to real windows. `overlays.rs`:
  borders and backdrops at rest; `window_effects.rs`: Windows' own border, title bar, corners.
- `layout/`: where tiles go (`split`, `dwindle`, `scrolling`, `edge_resize`, drops).
- `animation/peek_view/`: moves, opens, closes, resizes on peeks. `motions` (putting windows on
  peeks), `surfaces` (per-monitor surfaces, stacking), `ready` (kept peeks), `overlays` (copies
  moving with peeks), `stretch` (how resizes are drawn: scaled, filled, dissolving), `turn`
  (turned opens and closes over peeks).
- `animation/manager/`: the per-frame tick (`mod.rs`), `frame_timer` (timer thread, vsync),
  `workspace_switch` (switch surrogates), `edge_colors` (fill colors).
- `animation/scroll_view.rs`: scrolling-layout columns reaching onto other monitors.
- `overview/`: the WM side of the overview. `frame` (what it shows), `actions` (what is picked),
  `hot_corner`, `settings` (the `F2` settings panel's settings, live changes and saving).
- `config_files.rs`: reading and merging the config's files. `config_edit.rs`: writing settings
  back into them in place.
- `tab_bars.rs`, `auto_stack.rs`: stacks. `grab.rs`: grab and move. `flicker_log.rs`: the
  `GLAZEWM_FLICKER_LOG` diagnostics.

`packages/wm-platform/src/` (every Windows API call):

- `overview/`: the overview (ADR-0004). `model` (the WM's contract), `mod` (thread, messages),
  `screen` (a monitor's composition tree), `card`/`face`/`window_visual` (a workspace's card,
  its windows as captures), `expose` (windows spread side by side; pure, tested), `captures`,
  `layout/` (pure, tested: `places` is the one layout, the config's chain of places; `examples`
  checks the docs' layout examples), `motion` (compositor animations), `pacer` (per-frame
  thumbnail moves), `input`/`picking`/`drag`/`search`, and the settings panel (`settings`,
  `settings_panel`, `settings_paint`, `settings_keys`).
- `listeners/`: keyboard, mouse, window, display and grab input. `overlays/`: border, backdrop,
  drop indicator windows. `tab_bar/`: stack tab bar window, layout, painting.
- `window_peek.rs`, `peek_surface.rs`, `native_surrogate.rs`, `workspace_surrogate.rs`,
  `dwm_thumbnail.rs`: stand-ins' windows and DWM thumbnails. `turned_stand_in.rs`: windows turned
  in 3D from a capture (`platform_impl/windows/window_capture.rs`, `turned_visual.rs`).
- `window_edges.rs`, `edge_colors.rs`: sampling the colors along a window's edges at rest, and
  telling them apart in bands (pure, tested), which `backdrop_source.rs`' `FillSource` draws.
- `companion/`: other apps' windows drawn over ours (e.g. shades). `perf.rs`: the profiler.
- `platform_impl/windows/`: low-level Win32 and composition code.

Config: types and parsing in `wm-common/src/parsed_config.rs`; sample config in
`resources/assets/sample-config/`.

</code_map>

<output_guidelines>

- Be extremely concise. Sacrifice grammar for the sake of conciseness.
- Do not leave partial or simplified implementations.
- The required quality standard is high. Low quality code will be rejected.
- Do not proceed with solutions that are hacky. Solutions must be robust, maintainable, and extendable. Ask guiding questions if uncertain about a solution.

</output_guidelines>

<code_style_guidelines>

- Avoid `.unwrap()` wherever possible.
- For error handling:
  - Use `crate::Error` and `crate::Result` within the `wm-platform` crate.
  - Use `anyhow` in all other crates.
- For logging, use `tracing` macros (e.g. `tracing::info!("...")`).

</code_style_guidelines>

<code_comment_guidelines>

Keep comments proportionate. Most doc comments should be a line or two; diffs that are mostly
comments are hard to review and make a small change look larger than it is.

The exception is real, hard-won context: a subtle invariant, a platform API quirk, or the
reason a non-obvious approach was chosen. That is worth more lines than the function itself,
because it cannot be recovered from the code. Length is only a problem when it restates what
the code already says.

- Document what is not obvious from the signature: intent, caveats, invariants, why. Never
  restate the code or paraphrase the function name.
- One-line summary for most functions. Only add more when there is a real caveat.
- No section headers, examples, or platform notes unless they earn their place. They are the
  exception, not the default.
- No comments on trivial or self-explanatory code, no block banners, no changelog or
  narration comments ("now we do X", "fixed to handle Y").
- Use punctuation mark at the end of all comments.
- If using unsafe features, include a "SAFETY: ..." comment.
- Wrap type names in backticks (e.g. `NativeMonitor`).

Full structure, for the rare item that needs it (every part after the summary is optional and
usually omitted):

```rs
/// <Concise summary of the function or type>
///
/// (optional) <Notable caveats for usage (kept brief)>
///
/// (optional) <Describe return value if ambiguous (e.g. "Returns a vector of `NativeMonitor`, sorted by their position from left-to-right.")>
///
/// (optional) # Example usage
///
/// <Code block with example usage>
pub fn my_function() { ... }
```

</code_comment_guidelines>

<test_guidelines>

- Use `#[cfg(test)]` for test modules.
- Write unit tests for core functionality.

</test_guidelines>


<endpoint_safety_guidelines>

Development machines may run endpoint security (e.g. Microsoft Defender), and bursty
automation is easily mistaken for malware. Keep verification manual and low-volume.

- Screenshots: at most one or two per verification step. Never loop, poll, or burst-capture
  the screen. Prefer logs, IPC state queries, and tests over visual capture.
- Windows: do not spawn swarms of test/dummy windows. A couple of real windows is enough to
  verify tiling behaviour.
- No rapid automated input synthesis (simulated keystrokes/clicks in a loop), no repeated
  process spawn/kill cycles, no bulk enumeration of other processes' windows beyond what the
  WM itself needs.
- Anything else that could read as screen-scraping, keylogging, injection, or persistence is
  out of scope. If a check seems to need it, stop and ask first.
- Defender's `Bearfoos` verdict is a machine-learning guess about the whole binary, and the WM
  already sits near its threshold (keyboard hook, synthesized input, cloaking other apps'
  windows, auto-start). One new Windows call can tip it: `SetProcessInformation` with
  `ProcessPowerThrottling` (`3c09bb3`, reverted in `86e3ab1`) got the test build quarantined,
  and the same build without it ran clean. Don't add it back, and call out any new Windows
  API in a change bound for the test build, so a quarantine can be traced to it.

</endpoint_safety_guidelines>

<build_targets>

Two kinds of build, by machine:

- **Tryout build** (`tryout/<name>` branch): desktop PC only. May carry benchmarks, profiling
  runs, and automation.
- **Test build** (`test/<name>` branch): work laptop, which runs Defender. Always cut fresh
  from `tryout/<name>`, with everything listed below stripped in one commit. Never develop on a
  test branch: change the tryout branch, then cut the test branch again.

`main` holds the stripped tree too; the benchmarks below live on `tryout/one-surface`.

Always stripped from a test build:

- `packages/wm-cli/examples/perf_bench/`, plus `wm-cli`'s `[dev-dependencies]` and
  `[target.'cfg(windows)'.dev-dependencies]`, which only it uses. It drives bursty IPC
  workspace switching and, with `--dwm`, enumerates processes, loads the `PresentMon` DLL at
  runtime and attaches to `dwm.exe`. Likely why a build got quarantined as `Bearfoos` malware.
  Its `switch_modes.ps1` restarts the WM with the profiler on and moves windows between
  workspaces to compare the switch styles. Its `isolate_modes.ps1` restarts the WM once per
  `GLAZEWM_ISOLATE` mode, with the profiler on, and drives bursts of moves, floats,
  minimizes, resizes and switches, optionally under a queued IPC load (`--load`) and busy-loop
  CPU jobs (`-CpuLoad`), to compare how windows are drawn. It also starts a fixed set of
  programs once per run (`-Launch`) and closes their windows again. Its `results/<date>/`
  keeps past runs with the scripts that produced them (`bench-run.ps1` restarts the WM per
  mode and reorders tiles over IPC, the same way).
- `packages/wm-platform/examples/uncloak_all.rs`: walks and un-cloaks every top-level window.
- `resources/scripts/package.ps1`: the installer packaging script, which only the release
  workflow runs. Not needed to build or run the WM.
- Any benchmark, stress scenario, or automation script added later. Add it to this list in the
  same change that adds it.

Removing them from the tree (not just not running them) matters: `cargo test` builds every
example into an `.exe` under `target/`. Never set `GLAZEWM_PERF` on the laptop; the profiler
compiled into `wm` stays inert without it.

Cutting a test build:

```bash
git checkout -B test/<name> origin/tryout/<name>
git rm -r packages/wm-cli/examples/perf_bench packages/wm-platform/examples/uncloak_all.rs \
  resources/scripts/package.ps1
# Remove `wm-cli`'s two dev-dependency tables, then let `cargo build` update `Cargo.lock`.
cargo build --release && cargo test --workspace
git commit -am "chore: strip benchmarks and automation for test build"
git push --force-with-lease -u origin test/<name>
```

</build_targets>

## Agent skills

Everything the agent skills read or write lives in `docs/agents/`, apart from the feature docs.

### Issue tracker

GitHub Issues on `florensm/glazewm`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `docs/agents/GLOSSARY.md` and `docs/agents/adr/`, created when first needed. See `docs/agents/domain.md`.
