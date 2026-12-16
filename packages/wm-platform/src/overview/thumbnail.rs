//! The overview's thumbnails: live captures of windows and pictures it
//! draws, as composition visuals on each screen's window.
//!
//! They replace DWM thumbnails, which draw over every composition visual
//! of the window they are on, so nothing could be drawn over or around
//! them in 3D. They keep a DWM thumbnail's model: registered on a host,
//! the last registered on top, and placed by a source rect in the source's
//! own coordinates, a destination and a clip. A capture is shared by every
//! thumbnail of the same window, and stops once the last is dropped.

use std::{
  cell::RefCell,
  collections::HashMap,
  rc::{Rc, Weak},
  thread,
  time::{Duration, Instant},
};

use windows::Win32::{
  Foundation::{HWND, RECT},
  Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUNDSMALL, DWM_WINDOW_CORNER_PREFERENCE,
  },
  UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::IsZoomed},
};

use crate::{
  overview::thumbnails::visible_frame,
  platform_impl::{
    overview_visuals::{
      Content, Painting, ThumbnailVisual, VisualHost, VisualPlacement,
      WindowFeed,
    },
    window_capture::CaptureAlpha,
  },
};

/// The identity: a thumbnail shown flat.
pub(crate) const FLAT: [[f32; 4]; 4] = [
  [1.0, 0.0, 0.0, 0.0],
  [0.0, 1.0, 0.0, 0.0],
  [0.0, 0.0, 1.0, 0.0],
  [0.0, 0.0, 0.0, 1.0],
];

/// A 3D turn: a matrix turning about the origin, and the point in its
/// screen's coordinates it turns about.
pub(crate) type Tilt = ([[f32; 4]; 4], (f32, f32));

/// A window's corner radius at 96 DPI on Windows 11, by its preference.
const ROUND_CORNER: f32 = 8.0;
const SMALL_CORNER: f32 = 4.0;

thread_local! {
  /// Each screen window's visual tree, by `HWND`.
  static HOSTS: RefCell<HashMap<isize, Rc<VisualHost>>> =
    RefCell::new(HashMap::new());

  /// Live captures, by the captured window's `HWND`.
  static FEEDS: RefCell<HashMap<isize, Weak<Feed>>> =
    RefCell::new(HashMap::new());
}

/// Drops the visual tree on `host`, which must come before the window is
/// destroyed.
pub(crate) fn forget_host(host: HWND) {
  HOSTS.with(|hosts| hosts.borrow_mut().remove(&host.0));
}

/// Waits up to `limit` for every live capture's first frame, so a screen
/// shown next shows its windows from its first frame, and shows those
/// that came without a fade. Returns how many still have none.
pub(crate) fn wait_for_first_frames(limit: Duration) -> usize {
  let feeds = FEEDS.with(|feeds| {
    feeds
      .borrow()
      .values()
      .filter_map(Weak::upgrade)
      .collect::<Vec<_>>()
  });

  let deadline = Instant::now() + limit;
  while Instant::now() < deadline
    && feeds.iter().any(|feed| !feed.capture.has_frame())
  {
    thread::sleep(Duration::from_millis(1));
  }

  let mut missing = 0;
  for feed in &feeds {
    if feed.capture.has_frame() {
      let _ = feed.capture.show_ready();
    } else {
      missing += 1;
    }
  }
  missing
}

fn host(hwnd: HWND) -> Option<Rc<VisualHost>> {
  HOSTS.with(|hosts| {
    let mut hosts = hosts.borrow_mut();
    if let Some(host) = hosts.get(&hwnd.0) {
      return Some(host.clone());
    }
    match VisualHost::create(hwnd) {
      Ok(host) => {
        let host = Rc::new(host);
        hosts.insert(hwnd.0, host.clone());
        Some(host)
      }
      Err(err) => {
        tracing::warn!("Overview can't draw on its screen: {err}");
        None
      }
    }
  })
}

/// A window's live capture, and how its frames map onto the window.
struct Feed {
  capture: WindowFeed,
  hwnd: HWND,
  /// Where the capture's top-left is in the window's own coordinates,
  /// and the corner radius it shows with, as of `measured_for`.
  geometry: RefCell<FeedGeometry>,
}

#[derive(Clone, Copy, Default)]
struct FeedGeometry {
  measured_for: (i32, i32),
  origin: (f32, f32),
  corner: f32,
}

impl Feed {
  /// The capture of `source`, shared with every other thumbnail of it.
  fn of(source: HWND, alpha: CaptureAlpha) -> Option<Rc<Self>> {
    if let Some(feed) = FEEDS
      .with(|feeds| feeds.borrow().get(&source.0).and_then(Weak::upgrade))
    {
      return Some(feed);
    }

    let feed = match WindowFeed::start(source, alpha) {
      Ok(feed) => feed,
      Err(err) => {
        tracing::debug!("Overview can't capture {:#x}: {err}", source.0);
        return None;
      }
    };
    let feed = Rc::new(Self {
      capture: feed,
      hwnd: source,
      geometry: RefCell::new(FeedGeometry::default()),
    });
    FEEDS.with(|feeds| {
      let mut feeds = feeds.borrow_mut();
      feeds.retain(|_, feed| feed.strong_count() > 0);
      feeds.insert(source.0, Rc::downgrade(&feed));
    });
    Some(feed)
  }

  /// Its geometry for the frame showing now, measured again whenever the
  /// window's size changed.
  fn geometry(&self) -> FeedGeometry {
    let size = self.capture.size();
    let mut geometry = self.geometry.borrow_mut();
    if geometry.measured_for != size {
      *geometry = measure(self.hwnd, size);
    }
    *geometry
  }
}

/// Where a capture of `size` sits in `hwnd`'s own coordinates, and its
/// corner radius.
///
/// A capture shows the window's visible frame, without the invisible
/// resize borders a DWM thumbnail's source rect counts in; a window
/// without them, e.g. a popup, has its frame at its top-left.
#[allow(clippy::cast_precision_loss)]
fn measure(hwnd: HWND, size: (i32, i32)) -> FeedGeometry {
  let origin = visible_frame(hwnd)
    .filter(|frame| {
      (frame.right - frame.left - size.0).abs() <= 1
        && (frame.bottom - frame.top - size.1).abs() <= 1
    })
    .map_or((0.0, 0.0), |frame| (frame.left as f32, frame.top as f32));

  FeedGeometry {
    measured_for: size,
    origin,
    corner: corner_radius(hwnd),
  }
}

/// The radius DWM rounds `hwnd`'s corners with on screen, which a capture
/// leaves square.
#[allow(clippy::cast_precision_loss)]
fn corner_radius(hwnd: HWND) -> f32 {
  // SAFETY: `hwnd` is a window handle; a stale one reports not zoomed.
  if unsafe { IsZoomed(hwnd) }.as_bool() {
    return 0.0;
  }

  let mut preference = DWM_WINDOW_CORNER_PREFERENCE::default();
  // SAFETY: `preference` outlives the call and matches the attribute's
  // documented size; a failed call leaves it at the default.
  let _ = unsafe {
    DwmGetWindowAttribute(
      hwnd,
      DWMWA_WINDOW_CORNER_PREFERENCE,
      std::ptr::from_mut(&mut preference).cast(),
      u32::try_from(std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>())
        .unwrap_or(4),
    )
  };
  let radius = match preference {
    DWMWCP_DONOTROUND => return 0.0,
    DWMWCP_ROUNDSMALL => SMALL_CORNER,
    _ => ROUND_CORNER,
  };

  // SAFETY: No preconditions; 0 for a stale handle.
  let dpi = unsafe { GetDpiForWindow(hwnd) };
  radius * if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

/// What a thumbnail shows.
enum Source {
  Painting(Rc<RefCell<Painting>>),
  Feed(Rc<Feed>),
}

/// A window's live capture or a picture on an overview screen, hidden
/// until placed; drops off the screen with it.
pub(crate) struct Thumbnail {
  visual: ThumbnailVisual,
  source: Source,
  /// What was shown last, so placing it the same way sends nothing.
  shown: Option<VisualPlacement>,
  tilt: Option<Tilt>,
}

impl Thumbnail {
  /// Registers a live capture of window `source` on `host`, above
  /// everything registered there so far. `None` for a window that can't
  /// be captured.
  pub fn register(host: HWND, source: HWND) -> Option<Self> {
    Self::of_window(host, source, CaptureAlpha::Opaque)
  }

  /// [`register`](Self::register) for a window of the WM's own that is
  /// see-through in places, e.g. a border overlay.
  pub fn register_see_through(host: HWND, source: HWND) -> Option<Self> {
    Self::of_window(host, source, CaptureAlpha::Premultiplied)
  }

  fn of_window(
    host: HWND,
    source: HWND,
    alpha: CaptureAlpha,
  ) -> Option<Self> {
    let feed = Feed::of(source, alpha)?;
    let visual = Self::visual(host, &Content::Feed(&feed.capture))?;
    Some(Self::new(visual, Source::Feed(feed)))
  }

  /// Registers `painting` on `host`, above everything registered there so
  /// far.
  pub fn of_painting(
    host: HWND,
    painting: &Rc<RefCell<Painting>>,
  ) -> Option<Self> {
    let visual =
      Self::visual(host, &Content::Painting(&painting.borrow()))?;
    Some(Self::new(visual, Source::Painting(painting.clone())))
  }

  fn visual(host: HWND, content: &Content) -> Option<ThumbnailVisual> {
    let host = self::host(host)?;
    ThumbnailVisual::create(&host, content)
      .inspect_err(|err| {
        tracing::warn!("Failed to add an overview thumbnail: {err}");
      })
      .ok()
  }

  fn new(visual: ThumbnailVisual, source: Source) -> Self {
    Self {
      visual,
      source,
      shown: None,
      tilt: None,
    }
  }

  /// Turns it as `tilt` says from its next placing on, or lays it flat
  /// for `None`.
  pub fn set_tilt(&mut self, tilt: Option<Tilt>) {
    self.tilt = tilt;
  }

  /// Shows `source` at `dest`, cut to the part of `dest` inside `clip`, or
  /// hides it when none is or `opacity` is 0. `source` is in the source
  /// window's own coordinates, or the picture's.
  #[allow(clippy::cast_precision_loss)]
  pub fn place(
    &mut self,
    source: RECT,
    dest: RECT,
    clip: &RECT,
    opacity: u8,
  ) {
    let shown = RECT {
      left: dest.left.max(clip.left),
      top: dest.top.max(clip.top),
      right: dest.right.min(clip.right),
      bottom: dest.bottom.min(clip.bottom),
    };
    let source_w = (source.right - source.left) as f32;
    let source_h = (source.bottom - source.top) as f32;
    if opacity == 0
      || shown.right <= shown.left
      || shown.bottom <= shown.top
      || source_w <= 0.0
      || source_h <= 0.0
    {
      self.hide();
      return;
    }

    let (size, origin, corner) = match &self.source {
      Source::Painting(painting) => {
        (painting.borrow().size(), (0.0, 0.0), 0.0)
      }
      Source::Feed(feed) => {
        let geometry = feed.geometry();
        (feed.capture.size(), geometry.origin, geometry.corner)
      }
    };
    let scale_x = (dest.right - dest.left) as f32 / source_w;
    let scale_y = (dest.bottom - dest.top) as f32 / source_h;
    // Rounded only where nothing is cut off, as the window shows.
    let is_whole = shown == dest;

    let placement = VisualPlacement {
      shown: [
        shown.left as f32,
        shown.top as f32,
        (shown.right - shown.left) as f32,
        (shown.bottom - shown.top) as f32,
      ],
      content: [
        (dest.left - shown.left) as f32
          + (origin.0 - source.left as f32) * scale_x,
        (dest.top - shown.top) as f32
          + (origin.1 - source.top as f32) * scale_y,
        size.0 as f32 * scale_x,
        size.1 as f32 * scale_y,
      ],
      corner: if is_whole { corner * scale_x } else { 0.0 },
      opacity: f32::from(opacity) / f32::from(u8::MAX),
      matrix: {
        let at = translate(shown.left as f32, shown.top as f32);
        match &self.tilt {
          Some((turn, center)) => multiply(&at, &about(*center, turn)),
          None => at,
        }
      },
    };

    if self.shown == Some(placement) {
      return;
    }
    match self.visual.show(&placement) {
      Ok(()) => self.shown = Some(placement),
      Err(err) => {
        tracing::debug!("Failed to place an overview thumbnail: {err}");
      }
    }
  }

  pub fn hide(&mut self) {
    if self.shown.take().is_some() {
      let _ = self.visual.hide();
    }
  }
}

/// Turns a card leaning toward the cursor: `toward` is where the cursor
/// is from its center, from -1 to 1 across and down, and the edge it is
/// nearest comes toward the viewer, by up to `degrees`. Seen from
/// `distance` away, about `center`.
pub(crate) fn lean_tilt(
  center: (f32, f32),
  toward: (f32, f32),
  degrees: f32,
  distance: f32,
) -> Tilt {
  let turn = multiply(
    &multiply(
      &rotate_x((toward.1 * degrees).to_radians()),
      &rotate_y((toward.0 * degrees).to_radians()),
    ),
    &perspective(distance),
  );
  (turn, center)
}

/// About the X axis: a positive angle brings the bottom edge toward the
/// viewer.
fn rotate_x(radians: f32) -> [[f32; 4]; 4] {
  let (sin, cos) = radians.sin_cos();
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, cos, sin, 0.0],
    [0.0, -sin, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// About the Y axis: a positive angle brings the right edge toward the
/// viewer.
fn rotate_y(radians: f32) -> [[f32; 4]; 4] {
  let (sin, cos) = radians.sin_cos();
  [
    [cos, 0.0, sin, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [-sin, 0.0, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// Seen from `distance` in front: what comes toward the viewer (positive
/// z) grows, what goes away shrinks.
fn perspective(distance: f32) -> [[f32; 4]; 4] {
  let mut matrix = FLAT;
  matrix[2][3] = -1.0 / distance.max(1.0);
  matrix
}

/// `matrix` applied about `center`: moved there, turned, moved back.
pub(crate) fn about(
  center: (f32, f32),
  matrix: &[[f32; 4]; 4],
) -> [[f32; 4]; 4] {
  let to = translate(-center.0, -center.1);
  let back = translate(center.0, center.1);
  multiply(&multiply(&to, matrix), &back)
}

fn translate(x: f32, y: f32) -> [[f32; 4]; 4] {
  let mut matrix = FLAT;
  matrix[3][0] = x;
  matrix[3][1] = y;
  matrix
}

/// `a` then `b`, for row vectors.
pub(crate) fn multiply(
  a: &[[f32; 4]; 4],
  b: &[[f32; 4]; 4],
) -> [[f32; 4]; 4] {
  let mut out = [[0.0; 4]; 4];
  for (row, out_row) in out.iter_mut().enumerate() {
    for (column, cell) in out_row.iter_mut().enumerate() {
      *cell = (0..4).map(|k| a[row][k] * b[k][column]).sum();
    }
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  fn apply(matrix: &[[f32; 4]; 4], point: (f32, f32)) -> (f32, f32) {
    let v = [point.0, point.1, 0.0, 1.0];
    let mut out = [0.0; 4];
    for (column, cell) in out.iter_mut().enumerate() {
      *cell = (0..4).map(|k| v[k] * matrix[k][column]).sum();
    }
    (out[0] / out[3], out[1] / out[3])
  }

  #[test]
  fn turning_about_a_point_keeps_it_in_place() {
    let mut half_turn = FLAT;
    half_turn[0][0] = -1.0;
    half_turn[1][1] = -1.0;
    let matrix = about((10.0, 20.0), &half_turn);
    assert_eq!(apply(&matrix, (10.0, 20.0)), (10.0, 20.0));
    assert_eq!(apply(&matrix, (12.0, 20.0)), (8.0, 20.0));
  }

  #[test]
  fn leaning_brings_the_edge_nearest_the_cursor_toward_the_viewer() {
    let center = (500.0, 300.0);
    let (turn, at) = lean_tilt(center, (1.0, 0.0), 10.0, 2000.0);
    let matrix = about(at, &turn);
    let right = apply(&matrix, (700.0, 300.0));
    let left = apply(&matrix, (300.0, 300.0));
    // Nearer, the right edge shows further out than the left one.
    assert!(right.0 - center.0 > center.0 - left.0);
    assert_eq!(apply(&matrix, center), center);
  }

  #[test]
  fn flat_is_the_identity() {
    assert_eq!(multiply(&FLAT, &translate(3.0, 4.0)), translate(3.0, 4.0));
  }
}
