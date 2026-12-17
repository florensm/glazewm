//! Live captures of the windows the overview shows, one per window
//! however many cards show it (e.g. the special workspace, on every
//! screen).

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
};

use windows::{
  Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
  },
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
  /// Starts capturing window `hwnd`, posting `failed` to `notify` if that
  /// turns out to fail.
  fn start(hwnd: isize, notify: HWND, failed: u32) -> crate::Result<Self> {
    let notify = notify.0;
    let capture = WindowCapture::start_detached(
      HWND(hwnd),
      CaptureAlpha::Opaque,
      move || {
        // SAFETY: Posting to a window has no memory-safety requirements;
        // a destroyed one fails the call.
        let _ = unsafe {
          PostMessageW(HWND(notify), failed, WPARAM(0), LPARAM(0))
        };
      },
    )?;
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
pub(super) struct Feeds {
  live: HashMap<isize, Rc<Feed>>,

  /// Windows that could not be captured since the last open, e.g.
  /// minimized ones, so they aren't tried again on every frame.
  failed: HashSet<isize>,

  /// Told by message `failed_message` of a capture that failed.
  notify: HWND,
  failed_message: u32,
}

impl Feeds {
  /// Captures telling `notify` by message `failed_message` of one that
  /// failed once started, to show its window no more.
  pub fn new(notify: HWND, failed_message: u32) -> Self {
    Self {
      live: HashMap::new(),
      failed: HashSet::new(),
      notify,
      failed_message,
    }
  }

  /// The capture of window `hwnd`, started on first use. `None` for a
  /// window that can't be captured.
  pub fn get(&mut self, hwnd: isize) -> Option<Rc<Feed>> {
    if let Some(feed) = self.live.get(&hwnd) {
      if !feed.capture.has_failed() {
        return Some(feed.clone());
      }
      self.live.remove(&hwnd);
      self.failed.insert(hwnd);
    }
    if self.failed.contains(&hwnd) {
      return None;
    }

    match Feed::start(hwnd, self.notify, self.failed_message) {
      Ok(feed) => {
        let feed = Rc::new(feed);
        self.live.insert(hwnd, feed.clone());
        Some(feed)
      }
      Err(err) => {
        tracing::debug!("The overview can't capture {hwnd:#x}: {err}");
        self.failed.insert(hwnd);
        None
      }
    }
  }

  /// Whether a capture in use failed since it started, so the windows
  /// showing it must go.
  pub fn has_failed(&self) -> bool {
    self.live.values().any(|feed| feed.capture.has_failed())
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
