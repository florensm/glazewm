//! The windows a surrogate's copy of a window's backdrop is cut from (see
//! `OverlayCopies::carry_backdrop`).
//!
//! The backdrop shows the desktop behind its window, so it can't be one
//! copy moving with the window, as its ring or shadow is: it is the part
//! of a backdrop spanning the whole monitor that lies behind the window,
//! cut out anew every frame, with a copy of the window's own vignette
//! over it.

use std::{
  cell::{Cell, RefCell},
  rc::Rc,
  sync::Arc,
};

use windows::Win32::{
  Foundation::{HWND, RECT},
  UI::WindowsAndMessaging::HWND_BOTTOM,
};

use crate::{
  edge_colors::{Band, EdgeColors, MAX_BANDS},
  overlays::window::{OverlayKind, OverlayWindow},
  platform_impl::composition::{
    BackdropVisual, FillVisual, VignetteVisual,
  },
  BackdropOverlayParams, Color, Rect,
};

/// Sources no copy uses that are kept for their style coming back, e.g.
/// as focus returns to a window.
const MAX_IDLE_SOURCES: usize = 2;

/// Width of each of a [`FillSource`]'s two lanes, in physical pixels.
const FILL_LANE_WIDTH: i32 = 8;

/// Pixels along a lane's sides its copies leave out: a stretched thumbnail
/// blends its edge pixels with what is past them.
const FILL_LANE_MARGIN: i32 = 2;

/// How long a [`FillSource`]'s lanes are drawn, past any window's edge.
const FILL_LANE_LENGTH: i32 = 16_384;

thread_local! {
  /// Every source in use, shared by the copies of windows with the same
  /// style on the same monitor.
  static SOURCES: RefCell<Vec<Rc<BackdropSource>>> =
    const { RefCell::new(Vec::new()) };

  /// Every fill source in use, each by the copy of one window, and idle
  /// ones for the next.
  static FILL_SOURCES: RefCell<Vec<Rc<FillSource>>> =
    const { RefCell::new(Vec::new()) };
}

/// Drops all but `max_idle` of `sources` no copy uses.
fn drop_idle<T>(sources: &mut Vec<Rc<T>>, max_idle: usize) {
  let mut idle = 0;
  sources.retain(|source| {
    if Rc::strong_count(source) > 1 {
      return true;
    }
    idle += 1;
    idle <= max_idle
  });
}

/// A backdrop spanning a monitor, in a window hidden by its alpha, which
/// thumbnails of it leave out.
pub(crate) struct BackdropSource {
  /// Declared before `window`, which its visual tree is rooted to.
  composition: RefCell<BackdropVisual>,
  window: OverlayWindow,
  monitor: Rect,
  params: BackdropOverlayParams,
}

impl BackdropSource {
  /// The source of `params`' backdrop over `monitor`, shared with the
  /// other copies of it.
  ///
  /// Drawn without the vignette and rounding, which are each window's own
  /// (see `VignetteSource`), and pinned to the desktop.
  pub(crate) fn acquire(
    monitor: &Rect,
    params: BackdropOverlayParams,
  ) -> crate::Result<Rc<Self>> {
    let params = BackdropOverlayParams {
      vignette: 0.0,
      corner_radius: 0.0,
      parallax: 1.0,
      ..params
    };

    let cached = SOURCES.with(|sources| {
      sources
        .borrow()
        .iter()
        .find(|source| {
          &source.monitor == monitor && source.params == params
        })
        .cloned()
    });

    let source = if let Some(source) = cached {
      source
    } else {
      let source = Rc::new(Self::create(monitor, params)?);
      SOURCES.with(|sources| sources.borrow_mut().push(source.clone()));
      source
    };

    source.refresh();

    SOURCES.with(|sources| {
      drop_idle(&mut sources.borrow_mut(), MAX_IDLE_SOURCES);
    });

    Ok(source)
  }

  fn create(
    monitor: &Rect,
    params: BackdropOverlayParams,
  ) -> crate::Result<Self> {
    let mut window = OverlayWindow::create(
      OverlayKind::BackdropSource,
      monitor,
      HWND_BOTTOM,
    )?;
    window.set_alpha(0)?;
    let composition =
      BackdropVisual::create(window.hwnd(), monitor, params)?;
    window.place_at_bottom(monitor)?;

    Ok(Self {
      composition: RefCell::new(composition),
      window,
      monitor: monitor.clone(),
      params,
    })
  }

  /// Picks up a changed wallpaper, as the source is put to use.
  pub(crate) fn refresh(&self) {
    if let Err(err) = self.composition.borrow_mut().sync_backdrop() {
      tracing::warn!("Backdrop source refresh failed: {err}.");
    }
  }

  pub(crate) fn hwnd(&self) -> HWND {
    self.window.hwnd()
  }

  /// The monitor the source spans, whose coordinates thumbnails of it are
  /// cut in.
  pub(crate) fn monitor(&self) -> &Rect {
    &self.monitor
  }
}

/// A window's backdrop vignette alone, in a window of its own sized to the
/// window's frame and hidden by its alpha, for a copy of it to stretch
/// with the window.
pub(crate) struct VignetteSource {
  /// Declared before `window`, which its visual tree is rooted to.
  _composition: VignetteVisual,
  window: OverlayWindow,
  rect: Rect,
}

impl VignetteSource {
  /// Draws the vignette at `strength` over a window with its frame at
  /// `frame`.
  pub(crate) fn create(
    frame: &Rect,
    strength: f32,
  ) -> crate::Result<Self> {
    let mut window = OverlayWindow::create(
      OverlayKind::BackdropSource,
      frame,
      HWND_BOTTOM,
    )?;
    window.set_alpha(0)?;
    let composition = VignetteVisual::create(window.hwnd(), strength)?;
    window.place_at_bottom(frame)?;

    Ok(Self {
      _composition: composition,
      window,
      rect: frame.clone(),
    })
  }

  /// Moves the vignette over a window with its frame at `frame`.
  pub(crate) fn set_frame(&mut self, frame: &Rect) -> crate::Result<()> {
    if &self.rect == frame {
      return Ok(());
    }

    self.window.place_at_bottom(frame)?;
    self.rect = frame.clone();
    Ok(())
  }

  pub(crate) fn hwnd(&self) -> HWND {
    self.window.hwnd()
  }

  pub(crate) fn rect(&self) -> &Rect {
    &self.rect
  }
}

/// The colors along a window's edges, in a window hidden by its alpha,
/// which thumbnails of it leave out: what a surrogate stretches, across
/// each edge, over the part of a window's frame its app has yet to fill
/// (see `OverlayCopies::carry_fill`).
///
/// Two lanes, each as long as its edge: the right edge's down the window's
/// left side, and the bottom edge's along its top, beside that.
///
/// A thumbnail rather than a visual on the surrogate, as it is drawn in
/// the same DWM updates as the window's own, and above the backdrop's
/// copy, which a visual rooted on the surrogate would be under.
pub(crate) struct FillSource {
  /// Declared before `window`, which its visual tree is rooted to.
  composition: FillVisual,
  window: RefCell<OverlayWindow>,
  hwnd: HWND,
  colors: RefCell<Arc<EdgeColors>>,
  /// The size of the window frame its lanes reach along.
  reach: Cell<(i32, i32)>,
}

impl FillSource {
  /// A source showing `colors`, no other copy's: an idle one, or a new
  /// one.
  pub(crate) fn acquire(
    colors: &Arc<EdgeColors>,
  ) -> crate::Result<Rc<Self>> {
    let idle = FILL_SOURCES.with(|sources| {
      sources
        .borrow()
        .iter()
        .find(|source| Rc::strong_count(source) == 1)
        .cloned()
    });

    let source = if let Some(source) = idle {
      source.set_colors(colors)?;
      source
    } else {
      let source = Rc::new(Self::create(colors)?);
      FILL_SOURCES
        .with(|sources| sources.borrow_mut().push(source.clone()));
      source
    };

    FILL_SOURCES.with(|sources| {
      drop_idle(&mut sources.borrow_mut(), MAX_IDLE_SOURCES);
    });
    Ok(source)
  }

  /// At the primary monitor's top-left, which is always on screen, at the
  /// bottom of the z-order.
  fn create(colors: &Arc<EdgeColors>) -> crate::Result<Self> {
    let _scope = crate::perf::scope(crate::perf::Stage::FillSource);
    let rect = Rect::from_xy(0, 0, FILL_LANE_WIDTH, FILL_LANE_WIDTH);
    let mut window = OverlayWindow::create(
      OverlayKind::BackdropSource,
      &rect,
      HWND_BOTTOM,
    )?;
    window.set_alpha(0)?;

    let composition = FillVisual::create(window.hwnd(), 2 * MAX_BANDS)?;
    composition.set_parts(&lanes(colors))?;
    window.place_at_bottom(&rect)?;

    Ok(Self {
      composition,
      hwnd: window.hwnd(),
      window: RefCell::new(window),
      colors: RefCell::new(colors.clone()),
      reach: Cell::new((0, 0)),
    })
  }

  /// Shows `colors` from now on, in every copy of it.
  pub(crate) fn set_colors(
    &self,
    colors: &Arc<EdgeColors>,
  ) -> crate::Result<()> {
    if **self.colors.borrow() != **colors {
      self.composition.set_parts(&lanes(colors))?;
      *self.colors.borrow_mut() = colors.clone();
    }
    Ok(())
  }

  /// Has its lanes reach at least along a frame of `size`, as a copy draws
  /// nothing of what is past the window.
  pub(crate) fn reach(&self, size: (i32, i32)) -> crate::Result<()> {
    let reach = self.reach.get();
    let longer = (reach.0.max(size.0), reach.1.max(size.1));
    if longer == reach {
      return Ok(());
    }

    self.window.borrow_mut().place_at_bottom(&Rect::from_xy(
      0,
      0,
      FILL_LANE_WIDTH + longer.0,
      longer.1.max(FILL_LANE_WIDTH),
    ))?;
    self.reach.set(longer);
    Ok(())
  }

  pub(crate) fn hwnd(&self) -> HWND {
    self.hwnd
  }

  /// The part of its window with the colors `from` to `to` down a window's
  /// right edge.
  pub(crate) fn right_part(&self, from: i32, to: i32) -> RECT {
    let (top, bottom) = lane_part(from, to, self.reach.get().1);
    RECT {
      left: FILL_LANE_MARGIN,
      top,
      right: FILL_LANE_WIDTH - FILL_LANE_MARGIN,
      bottom,
    }
  }

  /// The part of its window with the colors `from` to `to` along a
  /// window's bottom edge.
  pub(crate) fn bottom_part(&self, from: i32, to: i32) -> RECT {
    let (left, right) = lane_part(from, to, self.reach.get().0);
    RECT {
      left: FILL_LANE_WIDTH + left,
      top: FILL_LANE_MARGIN,
      right: FILL_LANE_WIDTH + right,
      bottom: FILL_LANE_WIDTH - FILL_LANE_MARGIN,
    }
  }
}

/// `from` to `to` along a lane `reach` long, kept inside it: past its end,
/// its last pixel.
fn lane_part(from: i32, to: i32, reach: i32) -> (i32, i32) {
  let to = to.min(reach).max(1);
  (from.clamp(0, to - 1), to)
}

/// Where a [`FillSource`] draws each band of `colors`, and in what color.
fn lanes(colors: &EdgeColors) -> Vec<(Rect, Color)> {
  let lane = |bands: &[Band]| {
    let starts = std::iter::once(0)
      .chain(bands.iter().map(|band| band.until))
      .collect::<Vec<_>>();
    starts.into_iter().zip(bands.to_vec()).map(|(from, band)| {
      (from, band.until.min(FILL_LANE_LENGTH), band.color)
    })
  };

  let right = lane(&colors.right).map(|(from, to, color)| {
    (Rect::from_ltrb(0, from, FILL_LANE_WIDTH, to), color)
  });
  let bottom = lane(&colors.bottom).map(|(from, to, color)| {
    let rect = Rect::from_ltrb(
      FILL_LANE_WIDTH + from,
      0,
      FILL_LANE_WIDTH + to,
      FILL_LANE_WIDTH,
    );
    (rect, color)
  });
  right.chain(bottom).collect()
}

#[cfg(test)]
mod tests {
  use std::rc::Rc;

  use super::{drop_idle, lane_part, lanes};
  use crate::{
    edge_colors::{Band, EdgeColors},
    Color, Rect,
  };

  /// Each edge's bands follow one another down its lane, the lanes side by
  /// side.
  #[test]
  fn a_fills_lanes_hold_its_edges_bands() {
    let color = |r| Color {
      r,
      g: 0,
      b: 0,
      a: 255,
    };
    let band = |until, r| Band {
      until,
      color: color(r),
    };
    let colors = EdgeColors {
      right: vec![band(32, 1), band(i32::MAX, 2)],
      bottom: vec![band(i32::MAX, 3)],
    };

    assert_eq!(
      lanes(&colors),
      [
        (Rect::from_ltrb(0, 0, 8, 32), color(1)),
        (Rect::from_ltrb(0, 32, 8, 16_384), color(2)),
        (Rect::from_ltrb(8, 0, 16_392, 8), color(3)),
      ]
    );
  }

  /// A copy never reads past its lane, which would be see-through.
  #[test]
  fn a_lanes_part_stays_inside_it() {
    assert_eq!(lane_part(10, 500, 600), (10, 500));
    assert_eq!(lane_part(10, 700, 600), (10, 600));
    assert_eq!(lane_part(650, 700, 600), (599, 600));
    assert_eq!(lane_part(0, 10, 0), (0, 1));
  }

  /// Sources in use stay; of the rest, only the first `max_idle` do.
  #[test]
  fn drop_idle_keeps_those_in_use_and_the_first_idle_ones() {
    let in_use = Rc::new(0);
    let mut sources =
      vec![Rc::new(1), in_use.clone(), Rc::new(2), Rc::new(3)];

    drop_idle(&mut sources, 1);

    let kept = sources.iter().map(|source| **source).collect::<Vec<_>>();
    assert_eq!(kept, vec![1, 0]);
  }
}
