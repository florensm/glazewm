use std::{
  collections::HashMap,
  sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
  },
  time::{Duration, Instant},
};

use windows::Win32::{
  Foundation::{HWND, RECT},
  Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, HDC, SRCCOPY},
  UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible},
};

use crate::{
  edge_colors::{bands_along, dominant_color, EdgeColors, Rgb},
  native_surrogate::to_logical,
  platform_impl::{self, NativeWindow},
  surface::Surface,
  window_class, Rect,
};

/// Pixels along a window's edges left out when sampling their colors: its
/// own border and rounded corners.
const EDGE_SAMPLE_INSET: i32 = 4;

/// How far into a window its edges' colors are sampled, in logical pixels:
/// over twice as far as a scroll bar or a status bar reaches.
const EDGE_SAMPLE_DEPTH: f32 = 48.0;

/// Pixels that far in that decide the color at one place along an edge.
const SAMPLES_ACROSS: usize = 8;

/// Shared cache of recently sampled edge colors, keyed by window handle.
/// Mirrors the shape `AnimationManager` stores on the WM's main thread;
/// wrapped in `Arc<Mutex<_>>` so [`sample_edge_colors_async`]'s background
/// thread can insert into the same map the main thread reads from, without
/// routing the result back through the event loop.
pub type EdgeColorCache =
  Arc<Mutex<HashMap<isize, (Arc<EdgeColors>, Instant)>>>;

/// Samples `hwnd`'s edge colors on a background thread and inserts them
/// into `cache` once ready, instead of blocking the caller.
///
/// The two-`BitBlt` GPU->CPU readback takes 26-114ms, too long for the
/// WM's main thread -- and it stalls DWM while it runs, so it must not
/// overlap an animation either: sampled at a session's start, it tripled
/// keypress-to-motion latency. Callers sample once animations are idle,
/// for the window's *next* session. Reads the window's current rect, and
/// is a no-op if the window is gone, hidden, cloaked or minimized (its
/// screen pixels are something else) or sampling fails.
///
/// A sample is dropped if `animating` is set, or the window has moved, by
/// the time it is read: a stand-in or a border ring may then have crossed
/// the blocks it reads, and a ring's flat color wins over content.
///
/// `prune_len`/`ttl` mirror the caller's own cache-eviction policy (e.g.
/// `AnimationManager`'s
/// `EDGE_COLOR_CACHE_PRUNE_LEN`/`EDGE_COLOR_CACHE_TTL`) -- pruning happens
/// here, on the background thread, rather than on the caller's next
/// synchronous insert.
pub fn sample_edge_colors_async(
  hwnd: HWND,
  cache: EdgeColorCache,
  prune_len: usize,
  ttl: Duration,
  animating: Arc<AtomicBool>,
) {
  let hwnd_raw = hwnd.0;
  tokio::task::spawn_blocking(move || {
    let hwnd = HWND(hwnd_raw);
    let Some(source_rect) = sampleable_rect(hwnd) else {
      return;
    };
    let frame = to_logical(&source_rect, &compute_border_inset(hwnd));
    let scale = platform_impl::scale_factor_of(hwnd).unwrap_or(1.0);

    if let Some(colors) = sample_edge_colors(&frame, scale) {
      if animating.load(Ordering::Relaxed)
        || sampleable_rect(hwnd).as_ref() != Some(&source_rect)
      {
        return;
      }
      if let Ok(mut map) = cache.lock() {
        if map.len() >= prune_len {
          map.retain(|_, (_, inserted_at)| inserted_at.elapsed() < ttl);
        }
        map.insert(hwnd_raw, (Arc::new(colors), Instant::now()));
      }
    }
  });
}

/// Returns `hwnd`'s window rect if its pixels are on screen to sample.
fn sampleable_rect(hwnd: HWND) -> Option<Rect> {
  // SAFETY: Every call only reads state of `hwnd`; a stale handle fails.
  unsafe {
    if !IsWindow(hwnd).as_bool()
      || !IsWindowVisible(hwnd).as_bool()
      || IsIconic(hwnd).as_bool()
    {
      return None;
    }

    if NativeWindow::new(hwnd.0).is_cloaked().unwrap_or(true) {
      return None;
    }
  }

  window_rect(hwnd.0)
}

/// A window's `GetWindowRect`, or `None` if its handle went stale.
fn window_rect(hwnd: isize) -> Option<Rect> {
  NativeWindow::new(hwnd).frame_with_shadows().ok()
}

/// Samples the colors along the right and bottom edges of a window with
/// its frame at `frame`, on a display of `scale`, by `BitBlt`-ing a block
/// along each from the already-composited screen.
///
/// Each row across a block counts as the color most of it has, so neither
/// a scroll bar nor a status bar hides the page beside it. `None` for a
/// window too small to sample, or when GDI fails.
///
/// Reading from the DWM-composited screen rather than via `PrintWindow`
/// avoids allocating a full-resolution bitmap and forcing a GPU→CPU flush,
/// which is proportional to window area and becomes expensive on large
/// displays.
fn sample_edge_colors(frame: &Rect, scale: f32) -> Option<EdgeColors> {
  #[allow(clippy::cast_possible_truncation)]
  let depth = (EDGE_SAMPLE_DEPTH * scale) as i32;
  let inner = Rect::from_ltrb(
    frame.left + EDGE_SAMPLE_INSET,
    frame.top + EDGE_SAMPLE_INSET,
    frame.right - EDGE_SAMPLE_INSET,
    frame.bottom - EDGE_SAMPLE_INSET,
  );
  if inner.width() < depth || inner.height() < depth {
    return None;
  }

  let right = Rect::from_ltrb(
    inner.right - depth,
    inner.top,
    inner.right,
    inner.bottom,
  );
  let bottom = Rect::from_ltrb(
    inner.left,
    inner.bottom - depth,
    inner.right,
    inner.bottom,
  );

  let (right, bottom) = {
    let screen = ScreenDc::get()?;
    (screen.read(&right)?, screen.read(&bottom)?)
  };
  let along = |rows: Vec<Rgb>, length: i32| {
    bands_along(&rows, EDGE_SAMPLE_INSET, length, scale)
  };
  Some(EdgeColors {
    right: along(right.rows().collect(), frame.height()),
    bottom: along(bottom.columns().collect(), frame.width()),
  })
}

/// The screen's device context.
struct ScreenDc(HDC);

impl ScreenDc {
  fn get() -> Option<Self> {
    // SAFETY: A null HWND argument to GetDC returns the screen DC.
    let dc = unsafe { GetDC(HWND(0)) };
    (!dc.is_invalid()).then_some(Self(dc))
  }

  /// The screen's pixels in `area`.
  fn read(&self, area: &Rect) -> Option<EdgeBlock> {
    let mut surface = Surface::new(area.width(), area.height())?;
    // SAFETY: Both DCs are valid, and the surface is as large as `area`.
    unsafe {
      BitBlt(
        surface.dc,
        0,
        0,
        area.width(),
        area.height(),
        self.0,
        area.x(),
        area.y(),
        SRCCOPY,
      )
    }
    .ok()?;

    Some(EdgeBlock {
      pixels: surface.pixels().to_vec(),
      width: usize::try_from(area.width()).ok()?,
      height: usize::try_from(area.height()).ok()?,
    })
  }
}

impl Drop for ScreenDc {
  fn drop(&mut self) {
    // SAFETY: The DC came from `GetDC` and is released once.
    unsafe { ReleaseDC(HWND(0), self.0) };
  }
}

/// A block of pixels along a window's edge, `0x00RRGGBB`, by rows.
struct EdgeBlock {
  pixels: Vec<u32>,
  width: usize,
  height: usize,
}

impl EdgeBlock {
  /// The color most of each row has.
  fn rows(&self) -> impl Iterator<Item = Rgb> + '_ {
    (0..self.height)
      .filter_map(|y| self.dominant_across(self.width, |x| (x, y)))
  }

  /// The color most of each column has.
  fn columns(&self) -> impl Iterator<Item = Rgb> + '_ {
    (0..self.width)
      .filter_map(|x| self.dominant_across(self.height, |y| (x, y)))
  }

  /// The color most of [`SAMPLES_ACROSS`] pixels have, spread over the
  /// `depth` that `at` gives the `(x, y)` of.
  fn dominant_across(
    &self,
    depth: usize,
    at: impl Fn(usize) -> (usize, usize),
  ) -> Option<Rgb> {
    let samples: [Rgb; SAMPLES_ACROSS] = std::array::from_fn(|index| {
      let (x, y) = at((2 * index + 1) * depth / (2 * SAMPLES_ACROSS));
      let [_, rgb @ ..] = self.pixels[y * self.width + x].to_be_bytes();
      rgb
    });
    dominant_color(&samples)
  }
}

/// Computes the invisible border insets of `hwnd` in physical pixels.
///
/// Windows adds a transparent resize border (~7 px on left, right, bottom;
/// none on top) outside the visible window frame. Compares `GetWindowRect`
/// with `DWMWA_EXTENDED_FRAME_BOUNDS` to obtain per-side inset values.
///
/// Returns a zeroed `RECT` if either API call fails.
pub(crate) fn compute_border_inset(hwnd: HWND) -> RECT {
  let Some((window, frame)) = window_class::bounds_and_frame(hwnd) else {
    return RECT::default();
  };

  RECT {
    left: (frame.left - window.left).max(0),
    top: (frame.top - window.top).max(0),
    right: (window.right - frame.right).max(0),
    bottom: (window.bottom - frame.bottom).max(0),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Most of a row's pixels decide its color: not a scroll bar at the
  /// window's edge, nor, going down a column, a status bar under it.
  #[test]
  fn a_row_across_an_edge_has_the_color_most_of_it_has() {
    let (page, bar) = (0x00FF_FFFF, 0x0020_4060);
    let block = EdgeBlock {
      pixels: (0..48 * 2)
        .map(|index| if index % 48 < 31 { page } else { bar })
        .collect(),
      width: 48,
      height: 2,
    };

    assert_eq!(block.rows().collect::<Vec<_>>(), [[255; 3]; 2]);
    let columns = block.columns().collect::<Vec<_>>();
    assert_eq!(columns.len(), 48);
    assert_eq!((columns[0], columns[47]), ([255; 3], [32, 64, 96]));
  }
}
