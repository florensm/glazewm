//! One monitor's screen: a full-screen, topmost window with a visual tree
//! rooted on it.

use std::sync::OnceLock;

use windows::{
  core::{w, ComInterface},
  Foundation::Numerics::Vector2,
  Win32::{
    Foundation::HWND,
    System::WinRT::Composition::ICompositorDesktopInterop,
    UI::WindowsAndMessaging::{
      DestroyWindow, SetWindowPos, ShowWindow, HWND_TOPMOST,
      SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WS_EX_NOACTIVATE,
      WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    },
  },
  UI::Composition::{
    ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual,
  },
};

use super::screen_proc;
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  window_class, Color, Rect,
};

/// Window class of every screen's window.
const CLASS_NAME: windows::core::PCWSTR = w!("GlazeWM_OverviewV2");

/// Shade laid over the desktop, so an open overview shows.
const SCRIM: Color = Color {
  r: 0,
  g: 0,
  b: 0,
  a: 0x66,
};

/// Sizes a visual to its parent.
const FILL_PARENT: Vector2 = Vector2 { X: 1.0, Y: 1.0 };

pub(super) struct Screen {
  /// Declared before `window`, so the tree is released before the window
  /// it is rooted on.
  _visuals: Visuals,

  window: ScreenWindow,

  /// Bounds of the monitor it covers, in physical pixels.
  bounds: Rect,
}

impl Screen {
  /// A hidden screen, with its visual tree set up.
  pub(super) fn new() -> crate::Result<Self> {
    let window = ScreenWindow::create()?;
    let visuals = Visuals::create(window.0)?;

    Ok(Self {
      _visuals: visuals,
      window,
      bounds: Rect::from_xy(0, 0, 0, 0),
    })
  }

  pub(super) fn hwnd(&self) -> HWND {
    self.window.0
  }

  /// Covers `bounds` from now on, moving there at once if shown.
  pub(super) fn set_bounds(&mut self, bounds: &Rect, is_shown: bool) {
    if self.bounds == *bounds {
      return;
    }
    self.bounds = bounds.clone();
    if is_shown {
      self.show();
    }
  }

  /// Shows it over every other window on its monitor, without taking
  /// the foreground.
  pub(super) fn show(&self) {
    let bounds = &self.bounds;
    // SAFETY: `self.window` is the screen's window, on this thread.
    let result = unsafe {
      SetWindowPos(
        self.window.0,
        HWND_TOPMOST,
        bounds.x(),
        bounds.y(),
        bounds.width(),
        bounds.height(),
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
      )
    };
    if let Err(err) = result {
      tracing::warn!("Failed to show an overview screen: {err}");
    }
  }

  pub(super) fn hide(&self) {
    // SAFETY: `self.window` is the screen's window, on this thread.
    unsafe {
      ShowWindow(self.window.0, SW_HIDE);
    }
  }

  /// Whether `hwnd` is its window.
  pub(super) fn is(&self, hwnd: HWND) -> bool {
    self.window.0 == hwnd
  }
}

/// The screen's visual tree.
struct Visuals {
  /// Binds `root` to the window. Kept alive but never touched again:
  /// dropping it would unbind composition from the window.
  _target: DesktopWindowTarget,
  _root: ContainerVisual,
  _scrim: SpriteVisual,
}

impl Visuals {
  /// Roots a tree on `hwnd`, which must have been created with
  /// `WS_EX_NOREDIRECTIONBITMAP`.
  fn create(hwnd: HWND) -> crate::Result<Self> {
    let hwnd = hwnd.0;

    with_composition_thread(move |compositor, _| {
      // SAFETY: `hwnd` is a valid, already-created top-level window.
      let target = unsafe {
        compositor
          .cast::<ICompositorDesktopInterop>()?
          .CreateDesktopWindowTarget(HWND(hwnd), true)?
      };

      let root = compositor.CreateContainerVisual()?;
      root.SetRelativeSizeAdjustment(FILL_PARENT)?;

      let scrim = compositor.CreateSpriteVisual()?;
      scrim.SetRelativeSizeAdjustment(FILL_PARENT)?;
      scrim.SetBrush(
        &compositor.CreateColorBrushWithColor(to_ui_color(SCRIM))?,
      )?;

      root.Children()?.InsertAtBottom(&scrim)?;
      target.SetRoot(&root)?;

      Ok(Self {
        _target: target,
        _root: root,
        _scrim: scrim,
      })
    })
  }
}

/// A screen's window, destroyed on drop.
struct ScreenWindow(HWND);

impl ScreenWindow {
  /// A hidden, full-screen popup.
  ///
  /// `WS_EX_NOREDIRECTIONBITMAP`: only its visual tree draws it.
  /// `WS_EX_NOACTIVATE`: clicking a screen leaves the foreground, and so
  /// the keyboard, on the one the overview opened with; each still takes
  /// the foreground when asked to.
  fn create() -> crate::Result<Self> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    window_class::ensure_class_registered(
      &REGISTERED,
      CLASS_NAME,
      screen_proc,
    );

    window_class::create_popup(
      CLASS_NAME,
      WS_EX_TOPMOST
        | WS_EX_TOOLWINDOW
        | WS_EX_NOREDIRECTIONBITMAP
        | WS_EX_NOACTIVATE,
      &Rect::from_xy(0, 0, 0, 0),
      "overview v2 screen",
    )
    .map(Self)
  }
}

impl Drop for ScreenWindow {
  fn drop(&mut self) {
    // SAFETY: Created in `ScreenWindow::create` on this thread, and
    // destroyed once.
    unsafe {
      let _ = DestroyWindow(self.0);
    }
  }
}
