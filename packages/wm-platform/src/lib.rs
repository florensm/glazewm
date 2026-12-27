#![allow(clippy::missing_errors_doc)]
#![feature(iterator_try_collect)]

#[cfg(not(target_os = "windows"))]
compile_error!("GlazeWM only supports Windows.");

mod backdrop_source;
mod click_guard;
mod companion;
mod corner_bands;
mod dispatcher;
mod display;
mod dwm_thumbnail;
mod error;
mod event_loop;
mod external_color_source;
mod frame_clock;
mod hidden_alpha;
mod listeners;
mod models;
mod native_particles;
mod native_surrogate;
mod native_window;
mod overlays;
mod overview;
mod paint;
mod particles;
mod peek_surface;
pub mod perf;
mod platform_event;
mod platform_impl;
mod single_instance;
mod size_to_content;
mod spring;
mod surface;
mod system_accent_color;
mod tab_bar;
#[cfg(feature = "test_utils")]
pub mod test_utils;
mod text;
mod thread_bound;
mod transparency_effects;
mod turned_stand_in;
mod ui_thread;
mod window_class;
mod window_edges;
mod window_icons;
mod window_peek;
mod window_placer;
mod workspace_surrogate;

pub use click_guard::{ClickGuard, GuardedClick};
pub use companion::{cover::CompanionCover, CompanionCoverage};
pub use dispatcher::*;
pub use display::*;
pub use error::*;
pub use event_loop::*;
pub use external_color_source::*;
pub use frame_clock::FrameClock;
pub use listeners::{
  display::*,
  grab::{
    Gesture, GrabEnd, GrabEvent, GrabListener, GrabModifier, GrabSettings,
    ResizeEdges,
  },
  keybinding::*,
  mouse::*,
  window::*,
};
pub use models::*;
pub use native_surrogate::{NativeSurrogate, SurrogateBatch};
pub use native_window::*;
pub use overlays::{
  backdrop::NativeBackdropOverlay,
  border::NativeBorderOverlay,
  drop_indicator::{
    DropIndicatorMotion, DropIndicatorStyle, Glide, GlideCurve,
    NativeDropIndicator,
  },
  window::Overlay,
};
pub use overview::{
  dock::{OverviewArea, OverviewDock, OverviewDockEdge},
  look::{
    OverviewBackdrop, OverviewOutline, OverviewPanel, OverviewShadow,
  },
  model::*,
  settings::{
    OverviewSettingGroup, OverviewSettingId, OverviewSettingRow,
    OverviewSettings, OverviewSettingsAction, OverviewSettingsNote,
  },
  style::{
    OverviewBadgePosition, OverviewCardStates, OverviewCardWindows,
    OverviewCards, OverviewCardsClose, OverviewCardsMoves,
    OverviewCardsOpen, OverviewEasing, OverviewEasingPreset,
    OverviewExpose, OverviewExposeCards, OverviewExposeKeys,
    OverviewExposeMotion, OverviewExposeSearch, OverviewExposeStyle,
    OverviewLabelPosition, OverviewLayout, OverviewLayoutRule,
    OverviewMinimizedWindows, OverviewPose, OverviewSearch,
    OverviewSearchField, OverviewSearchMisses, OverviewSearchPosition,
    OverviewStaggerOrder, OverviewTransition,
  },
  NativeOverview,
};
pub use particles::{
  ParticleBurst, ParticleEdges, ParticleEffects, ParticleLook,
  ParticleSource, ParticleStyle,
};
pub use peek_surface::PeekSurface;
pub use platform_event::*;
pub use single_instance::*;
pub use spring::SpringParams;
pub use system_accent_color::*;
pub use tab_bar::{layout::TabAction, native::NativeStackTabBar};
pub use thread_bound::*;
pub use turned_stand_in::{Turn, TurnedStandIn};
pub use ui_thread::UiThread;
pub use window_edges::{sample_edge_color_async, EdgeColorCache};
pub use window_peek::{FillPlace, WindowPeek};
pub use window_placer::WindowPlacer;
pub use workspace_surrogate::{stacking_ranks, WorkspaceSurrogate};

/// Stops Windows from creating "ghost" windows for this process.
///
/// Every overlay and surrogate window is created on the WM's own thread,
/// which runs a Tokio loop and only handles sent messages (see
/// [`process_sent_messages`]), never posted input. Windows judges a window
/// whose input goes unread to be hung (see `NativeBackdropOverlay`'s
/// `create_window`).
/// For a hung top-level window Windows substitutes a *ghost* window of its
/// own — the "Not Responding" stand-in — and that ghost is a real,
/// hit-testable window owned by user32, so the `WS_EX_TRANSPARENT` that
/// makes our own overlays click-through does not apply to it. A ghost
/// standing in for a full-screen surrogate swallows mouse input across the
/// desktop, including the taskbar, while the keyboard hook keeps working
/// because it is global and never reaches a window at all.
///
/// Call once, before any window is created.
pub fn disable_window_ghosting() {
  unsafe {
    // SAFETY: No preconditions and no failure mode; the call takes no
    // arguments, returns nothing, and only affects this process.
    windows::Win32::UI::WindowsAndMessaging::DisableProcessWindowsGhosting(
    );
  }
}

/// How many shell operations (cloaking a window, a taskbar button) the
/// calling thread has made so far, and their total time. Each is a
/// blocking call into Explorer, so the difference across some work is how
/// long it waited on Explorer.
#[must_use]
pub fn shell_calls() -> (u32, std::time::Duration) {
  platform_impl::com::shell_calls()
}

/// Handles messages other threads have sent to this thread's windows,
/// leaving posted messages (input, paint) queued.
///
/// The WM's own thread runs a Tokio loop rather than a message loop, yet
/// owns every overlay and surrogate window. Without this, a thread sending
/// to one of them -- e.g. an app broadcasting `WM_SETTINGCHANGE` with
/// `SendMessage` -- blocks until the WM happens to pump, and Windows
/// reports the WM as not responding after 5 seconds.
pub fn process_sent_messages() {
  use windows::Win32::UI::WindowsAndMessaging::{
    PeekMessageW, MSG, PM_NOREMOVE, PM_QS_SENDMESSAGE,
  };

  let mut msg = MSG::default();

  // SAFETY: `msg` outlives the call. With `PM_QS_SENDMESSAGE` the call
  // only runs pending sent messages through their window procedures;
  // `PM_NOREMOVE` leaves anything it finds in the queue.
  let _ = unsafe {
    PeekMessageW(&raw mut msg, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE)
  };
}

/// The registration order the next DWM thumbnail gets: a peek whose
/// thumbnails are all below it has registered nothing since.
#[must_use]
pub fn next_thumbnail_order() -> u64 {
  dwm_thumbnail::next_order()
}

/// `tracing` target of the WM's opt-in flicker log, which the platform
/// layer reports what only it sees to (e.g. a stand-in drawing a window
/// without its companion).
pub const FLICKER_LOG_TARGET: &str = "glazewm::flicker";

/// Where `window`'s companion (e.g. shades' recolored copy of it) is
/// relative to the window.
#[must_use]
pub fn companion_coverage(window: &NativeWindow) -> CompanionCoverage {
  companion::coverage(window.hwnd())
}

/// `window`'s companion (e.g. shades' recolored copy of it), if it is on
/// screen, i.e. shown and not cloaked.
#[must_use]
pub fn companion_on_screen(window: &NativeWindow) -> Option<NativeWindow> {
  companion::Companion::find(window.hwnd())
    .filter(|companion| companion.is_on_screen())
    .map(|companion| {
      platform_impl::NativeWindow::new(companion.hwnd().0).into()
    })
}

/// Puts `window` back directly below its companion (e.g. shades' recolored
/// copy of it) if it was raised past it, so the companion covers it again
/// without waiting for its owner to notice. Returns whether it did.
pub fn keep_below_companion(window: &NativeWindow) -> crate::Result<bool> {
  companion::keep_below(window.hwnd())
}

/// Which of `windows` are in front already of every other app's window on
/// screen in `area`, and, if `in_order`, stacked in the order given, front
/// to back.
///
/// Leaves out of it the always-on-top band and `raised`, a window about to
/// go on top of them all.
#[must_use]
pub fn are_in_front(
  windows: &[NativeWindow],
  in_order: bool,
  raised: Option<&NativeWindow>,
  area: &Rect,
) -> Vec<bool> {
  let windows = windows.iter().map(NativeWindow::hwnd).collect::<Vec<_>>();
  window_class::are_in_front(
    &windows,
    in_order,
    raised.map(NativeWindow::hwnd),
    area,
  )
}

/// Scans for companion windows at rest, so a ready peek's next motion
/// finds its window's companion without a scan of its own.
pub fn refresh_companions_at_rest() {
  companion::Companion::refresh_at_rest();
}

/// Waits for the next DWM composition frame to complete.
///
/// Used to synchronize animation ticks to vsync so surrogate updates reach
/// the compositor on every rendered frame without timer-resolution jitter.
pub fn dwm_flush() {
  let _scope = perf::scope(perf::Stage::DwmFlush);

  unsafe {
    // SAFETY: No preconditions; `DwmFlush` is safe to call from any thread
    // and blocks until the next DWM composition frame is ready.
    let _ = windows::Win32::Graphics::Dwm::DwmFlush();
  }
}

/// Per-monitor vsync waiter using `IDXGIOutput::WaitForVBlank`.
///
/// Unlike `DwmFlush`, which aligns to the primary monitor's global
/// composition cycle, this waits for the vertical-blank signal of a
/// specific monitor.
#[derive(Clone)]
pub struct DxgiVsyncWaiter {
  output: windows::Win32::Graphics::Dxgi::IDXGIOutput,
  /// `HMONITOR` handle of the monitor this waiter was created for.
  monitor_handle: isize,
  /// Refresh period of the monitor's display mode, in microseconds.
  ///
  /// The highest rate of a panel with a dynamic refresh rate, which may
  /// be running slower: [`FrameClock`] measures the period in use.
  period_us: u64,
}

/// Process-wide cache for the `IDXGIFactory` used by
/// [`DxgiVsyncWaiter::for_monitor`].
///
/// `CreateDXGIFactory` measured at ~11ms on real hardware with an external
/// monitor attached (vs. ~0.2ms for the actual adapter/output enumeration
/// that follows it) -- so re-running it on every single move/resize
/// gesture (`for_monitor` is called fresh per gesture; see its doc comment
/// for why the returned `IDXGIOutput` itself is deliberately *not* cached
/// across idle gaps) was a real, measured stutter at the start of every
/// gesture. The factory itself doesn't have that go-stale-and-hang risk
/// `IDXGIOutput` does -- `IsCurrent` is the documented, cheap way to check
/// whether a cached factory is still valid after a display topology
/// change, so it's safe to reuse across gestures and even across monitors.
static DXGI_FACTORY: std::sync::OnceLock<
  std::sync::Mutex<Option<windows::Win32::Graphics::Dxgi::IDXGIFactory>>,
> = std::sync::OnceLock::new();

/// Returns a live `IDXGIFactory`, reusing the cached one when
/// `IDXGIFactory::IsCurrent` confirms it's still valid, recreating it
/// otherwise. See [`DXGI_FACTORY`]'s doc comment for why this is cached
/// but [`DxgiVsyncWaiter`]'s per-monitor `IDXGIOutput` is not.
fn cached_dxgi_factory(
) -> windows::core::Result<windows::Win32::Graphics::Dxgi::IDXGIFactory> {
  use windows::{
    core::ComInterface, Win32::Graphics::Dxgi::CreateDXGIFactory,
  };

  let cell = DXGI_FACTORY.get_or_init(|| std::sync::Mutex::new(None));
  let mut guard = cell
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner);

  if let Some(factory) = guard.as_ref() {
    // `IsCurrent` is declared on `IDXGIFactory1`, not the base
    // `IDXGIFactory` -- every real DXGI factory implements it (available
    // since Windows 8), so this cast never fails in practice.
    let is_current = factory
      .cast::<windows::Win32::Graphics::Dxgi::IDXGIFactory1>()
      // SAFETY: `factory1` is a live `IDXGIFactory1` kept alive by this
      // cache.
      .is_ok_and(|factory1| unsafe { factory1.IsCurrent() }.as_bool());
    if is_current {
      return Ok(factory.clone());
    }
  }

  // SAFETY: No preconditions for `CreateDXGIFactory`.
  let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory =
    unsafe { CreateDXGIFactory()? };
  *guard = Some(factory.clone());
  Ok(factory)
}

/// A graphics adapter and the displays it drives.
pub(crate) struct DisplayAdapter {
  /// Identifies the adapter among those of this boot.
  pub(crate) luid: (u32, i32),
  pub(crate) name: String,
  /// GDI device names of its displays, e.g. `\\.\DISPLAY1`.
  pub(crate) displays: Vec<String>,
}

/// Every graphics adapter, with the displays each drives.
///
/// On a laptop with two GPUs the internal panel usually hangs off the
/// integrated one and external ports often off the discrete one.
pub(crate) fn display_adapters() -> crate::Result<Vec<DisplayAdapter>> {
  use windows::Win32::Graphics::Dxgi::{
    DXGI_ADAPTER_DESC, DXGI_OUTPUT_DESC,
  };

  let factory = cached_dxgi_factory()?;
  let mut adapters = Vec::new();

  // SAFETY: `factory` is live; an index past the last adapter or output
  // returns an error, which ends its loop. The descriptions are
  // stack-allocated out-parameters.
  unsafe {
    while let Ok(adapter) =
      factory.EnumAdapters(u32::try_from(adapters.len())?)
    {
      let mut desc = DXGI_ADAPTER_DESC::default();
      adapter.GetDesc(&raw mut desc)?;

      let mut displays = Vec::new();
      while let Ok(output) =
        adapter.EnumOutputs(u32::try_from(displays.len())?)
      {
        let mut output_desc = DXGI_OUTPUT_DESC::default();
        output.GetDesc(&raw mut output_desc)?;
        displays.push(wide_to_string(&output_desc.DeviceName));
      }

      adapters.push(DisplayAdapter {
        luid: (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart),
        name: wide_to_string(&desc.Description),
        displays,
      });
    }
  }

  Ok(adapters)
}

/// The text of a fixed-size wide string field, up to its terminator.
fn wide_to_string(wide: &[u16]) -> String {
  let len = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
  String::from_utf16_lossy(&wide[..len])
}

impl DxgiVsyncWaiter {
  /// Returns the `HMONITOR` handle this waiter was created for.
  #[must_use]
  pub fn monitor_handle(&self) -> isize {
    self.monitor_handle
  }

  /// Returns the frame period of the monitor's display mode in
  /// microseconds.
  #[must_use]
  pub fn frame_period_us(&self) -> u64 {
    self.period_us
  }

  /// Returns the `HMONITOR` handle of the monitor nearest to `hwnd`.
  #[must_use]
  pub fn window_monitor(hwnd: windows::Win32::Foundation::HWND) -> isize {
    use windows::Win32::Graphics::Gdi::{
      MonitorFromWindow, MONITOR_DEFAULTTONEAREST,
    };
    // SAFETY: `MonitorFromWindow` accepts any `HWND`; invalid handles
    // yield a null `HMONITOR`.
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0
  }

  /// Locates the `IDXGIOutput` whose `HMONITOR` matches `monitor_handle`.
  ///
  /// Enumerates all DXGI adapters and their outputs. Returns `Err` when
  /// DXGI is unavailable or no output matches the given handle.
  pub fn for_monitor(monitor_handle: isize) -> crate::Result<Self> {
    use windows::Win32::Graphics::{
      Dxgi::DXGI_OUTPUT_DESC, Gdi::HMONITOR,
    };

    let factory = cached_dxgi_factory()?;

    let mut ai = 0u32;
    loop {
      // SAFETY: `factory` is a valid `IDXGIFactory1`; an out-of-range `ai`
      // just returns `DXGI_ERROR_NOT_FOUND`, handled below.
      let Ok(adapter) = (unsafe { factory.EnumAdapters(ai) }) else {
        break; // DXGI_ERROR_NOT_FOUND â€” no more adapters.
      };
      let mut oi = 0u32;
      loop {
        // SAFETY: `adapter` is a valid `IDXGIAdapter` from `EnumAdapters`
        // above; an out-of-range `oi` just returns an error, handled
        // below.
        let Ok(output) = (unsafe { adapter.EnumOutputs(oi) }) else {
          break; // No more outputs on this adapter.
        };
        let mut desc = DXGI_OUTPUT_DESC::default();
        // SAFETY: `output` is a valid `IDXGIOutput`; `desc` is
        // stack-allocated and passed as an out-parameter per the
        // windows-rs 0.52 convention.
        if unsafe { output.GetDesc(&raw mut desc) }.is_ok()
          && desc.Monitor == HMONITOR(monitor_handle)
        {
          let period_us = Self::query_frame_period_us(&desc.DeviceName);
          return Ok(Self {
            output,
            monitor_handle,
            period_us,
          });
        }
        oi += 1;
      }
      ai += 1;
    }
    Err(crate::Error::DisplayNotFound)
  }

  /// Queries the current refresh period (microseconds per vblank) for the
  /// GDI device named by `device_name`.
  ///
  /// Reads the active display mode via `EnumDisplaySettingsW`. Returns the
  /// 60 Hz period (`16_667`) when the rate is unavailable or reported as
  /// the hardware-default sentinel (`0` or `1`).
  #[allow(clippy::cast_possible_truncation)]
  fn query_frame_period_us(device_name: &[u16; 32]) -> u64 {
    use windows::{
      core::PCWSTR,
      Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
      },
    };

    const DEFAULT_60HZ_US: u64 = 16_667;

    let mut devmode = DEVMODEW {
      dmSize: std::mem::size_of::<DEVMODEW>() as u16,
      ..Default::default()
    };

    // SAFETY: `device_name` is a null-terminated wide string from
    // `DXGI_OUTPUT_DESC`; `devmode` is stack-allocated with `dmSize` set
    // per the `EnumDisplaySettingsW` contract.
    let ok = unsafe {
      EnumDisplaySettingsW(
        PCWSTR(device_name.as_ptr()),
        ENUM_CURRENT_SETTINGS,
        &raw mut devmode,
      )
    }
    .as_bool();

    if !ok || devmode.dmDisplayFrequency <= 1 {
      return DEFAULT_60HZ_US;
    }

    1_000_000 / u64::from(devmode.dmDisplayFrequency)
  }

  /// Blocks until the next vertical-blank signal from this output.
  /// Returns whether it waited: not on an error.
  #[must_use]
  pub fn wait(&self) -> bool {
    // SAFETY: `self.output` is a valid `IDXGIOutput` kept alive by the
    // `Clone`-counted reference.
    unsafe { self.output.WaitForVBlank() }.is_ok()
  }
}

/// RAII guard that reverts an MMCSS thread registration on drop.
///
/// Obtain via [`try_set_thread_mmcss`]. Dropping this guard calls
/// `AvRevertMmThread`, restoring the thread to normal scheduling. This
/// ensures cleanup even if the animation thread exits through an
/// early-return path.
pub struct MmcssGuard(isize);

impl Drop for MmcssGuard {
  fn drop(&mut self) {
    use windows::Win32::System::LibraryLoader::{
      GetModuleHandleW, GetProcAddress,
    };

    type AvRevertFn = unsafe extern "system" fn(isize) -> i32;

    static FN: std::sync::OnceLock<Option<AvRevertFn>> =
      std::sync::OnceLock::new();

    let Some(f) = *FN.get_or_init(|| {
      // SAFETY: avrt.dll was already loaded by `try_set_thread_mmcss`.
      unsafe {
        let module =
          GetModuleHandleW(windows::core::w!("avrt.dll")).ok()?;
        let proc =
          GetProcAddress(module, windows::core::s!("AvRevertMmThread"))?;
        Some(std::mem::transmute::<
          unsafe extern "system" fn() -> isize,
          AvRevertFn,
        >(proc))
      }
    }) else {
      return;
    };

    // SAFETY: `self.0` is a valid AVRT handle from
    // `AvSetMmThreadCharacteristicsW`.
    unsafe { f(self.0) };
  }
}

/// Registers the calling thread with the Multimedia Class Scheduler
/// Service (MMCSS) for display post-processing.
///
/// MMCSS gives the thread near-real-time scheduling guarantees beyond
/// `THREAD_PRIORITY_HIGHEST`, reducing OS scheduling jitter after a vsync
/// wake-up. This is the mechanism Windows uses internally for DWM, video
/// players, and game render threads.
///
/// Returns a [`MmcssGuard`] that automatically reverts the registration on
/// drop, or `None` if `avrt.dll` is unavailable or registration fails.
pub fn try_set_thread_mmcss() -> Option<MmcssGuard> {
  use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryW,
  };

  type AvSetMmFn =
    unsafe extern "system" fn(*const u16, *mut u32) -> isize;

  static FN: std::sync::OnceLock<Option<AvSetMmFn>> =
    std::sync::OnceLock::new();

  let f = (*FN.get_or_init(|| {
    // SAFETY: `avrt.dll` is a standard system library present on Vista+.
    unsafe {
      let module = LoadLibraryW(windows::core::w!("avrt.dll")).ok()?;
      let proc = GetProcAddress(
        module,
        windows::core::s!("AvSetMmThreadCharacteristicsW"),
      )?;
      Some(std::mem::transmute::<
        unsafe extern "system" fn() -> isize,
        AvSetMmFn,
      >(proc))
    }
  }))?;

  // "DisplayPostProcessing" is the MMCSS task class used by DWM and video
  // renderers. It grants near-real-time scheduling priority.
  let task: Vec<u16> = "DisplayPostProcessing\0".encode_utf16().collect();
  let mut idx: u32 = 0;

  // SAFETY: `task` is a null-terminated wide string; `idx` is a valid
  // stack-allocated output parameter.
  let handle = unsafe { f(task.as_ptr(), &raw mut idx) };

  if handle != 0 {
    Some(MmcssGuard(handle))
  } else {
    None
  }
}

/// Sets the calling thread's scheduling priority to highest.
///
/// Called at the start of the animation timer thread to reduce scheduling
/// jitter between the DWM vsync wake-up and tick delivery to the Tokio
/// runtime.
pub fn set_thread_priority_highest() {
  use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
  };
  // SAFETY: `GetCurrentThread` returns a pseudo-handle valid for the
  // lifetime of the calling thread. `SetThreadPriority` has no
  // preconditions beyond a valid handle and a recognised priority value.
  unsafe {
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
  }
}

// TODO: Avoid exposing `windows` crate types in the public API.
pub use windows::Win32::{
  Foundation::HWND,
  UI::WindowsAndMessaging::{
    HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOSENDCHANGING,
    SWP_NOZORDER, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_CHILD,
    WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_MAXIMIZEBOX, WS_VISIBLE,
  },
};

#[cfg(test)]
mod tests {
  use super::wide_to_string;

  #[test]
  fn wide_string_ends_at_its_terminator() {
    let mut name = [0u16; 8];
    for (slot, unit) in name.iter_mut().zip("GPU 1".encode_utf16()) {
      *slot = unit;
    }
    assert_eq!(wide_to_string(&name), "GPU 1");

    let full = "ABCD".encode_utf16().collect::<Vec<_>>();
    assert_eq!(wide_to_string(&full), "ABCD");
  }
}
