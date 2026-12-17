//! Live captures of the windows the overview shows, one per window
//! however many cards show it (e.g. the special workspace, on every
//! screen).

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
};

use windows::{
  Win32::Foundation::HWND,
  UI::Composition::{
    CompositionPropertySet, CompositionStretch, CompositionSurfaceBrush,
  },
};

use crate::platform_impl::{
  composition::with_composition_thread,
  window_capture::{CaptureAlpha, WindowCapture},
};

/// A window's capture, and a brush showing it.
pub(super) struct Feed {
  capture: WindowCapture,
  brush: CompositionSurfaceBrush,
}

impl Feed {
  fn start(hwnd: isize) -> crate::Result<Self> {
    let capture = WindowCapture::start(HWND(hwnd), CaptureAlpha::Opaque)?;
    let surface = capture.surface().clone();
    let brush = with_composition_thread(move |compositor, _| {
      let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
      brush.SetStretch(CompositionStretch::Fill)?;
      Ok(brush)
    })?;

    Ok(Self { capture, brush })
  }

  pub fn brush(&self) -> &CompositionSurfaceBrush {
    &self.brush
  }

  /// Holds a `Ready` scalar rising from 0 to 1 once its first frame shows.
  pub fn ready(&self) -> &CompositionPropertySet {
    self.capture.ready()
  }

  pub fn has_frame(&self) -> bool {
    self.capture.has_frame()
  }

  /// Shows it at once, without fading in, once its first frame came.
  pub fn show_ready(&self) {
    if let Err(err) = self.capture.show_ready() {
      tracing::debug!("Failed to show a capture as ready: {err}");
    }
  }
}

/// The captures in use, by window handle.
#[derive(Default)]
pub(super) struct Feeds {
  live: HashMap<isize, Rc<Feed>>,

  /// Windows that could not be captured since the last open, e.g.
  /// minimized ones, so they aren't tried again on every frame.
  failed: HashSet<isize>,
}

impl Feeds {
  /// The capture of window `hwnd`, started on first use. `None` for a
  /// window that can't be captured.
  pub fn get(&mut self, hwnd: isize) -> Option<Rc<Feed>> {
    if let Some(feed) = self.live.get(&hwnd) {
      return Some(feed.clone());
    }
    if self.failed.contains(&hwnd) {
      return None;
    }

    match Feed::start(hwnd) {
      Ok(feed) => {
        let feed = Rc::new(feed);
        self.live.insert(hwnd, feed.clone());
        Some(feed)
      }
      Err(err) => {
        tracing::debug!("Overview v2 can't capture {hwnd:#x}: {err}");
        self.failed.insert(hwnd);
        None
      }
    }
  }

  /// Stops the captures no card shows any more.
  pub fn drop_unused(&mut self) {
    self.live.retain(|_, feed| Rc::strong_count(feed) > 1);
  }

  /// Tries the windows that could not be captured again.
  pub fn retry_failed(&mut self) {
    self.failed.clear();
  }

  /// Stops every capture, and tries those that failed again from now on.
  pub fn clear(&mut self) {
    self.live.clear();
    self.failed.clear();
  }
}
