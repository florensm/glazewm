use std::time::Duration;

use windows::Win32::Foundation::HWND;

use crate::{
  companion::is_above,
  overlays::window::{OverlayKind, OverlayWindow},
  platform_impl::composition::DropIndicatorVisual,
  Color, Rect,
};

/// How a drop indicator looks and moves.
#[derive(Clone, Debug)]
pub struct DropIndicatorStyle {
  pub color: Color,

  /// Radius of its outer corners.
  pub corner_radius: f32,

  pub motion: DropIndicatorMotion,
}

/// How a drop indicator moves, all of it played by the compositor.
#[derive(Clone, Debug, PartialEq)]
pub struct DropIndicatorMotion {
  /// Its way from one drop target to the next; `None` to jump there.
  pub glide: Option<Glide>,

  /// How long it fades in as it appears; zero to appear at once.
  pub fade_in: Duration,
}

/// A motion the compositor plays by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Glide {
  /// At least 1 ms, the shortest the compositor plays.
  pub duration: Duration,
  pub curve: GlideCurve,
}

/// The curve a glide eases along, from 0 at its start to 1 at its end.
#[derive(Clone, Debug, PartialEq)]
pub enum GlideCurve {
  /// A cubic Bézier's control points, `[x1, y1, x2, y2]`. Not for one
  /// that overshoots, which could take a size below 0 on the way.
  Bezier([f32; 4]),

  /// Any other: how far along it is after each of as many even steps,
  /// with straight lines between them.
  Steps(Vec<f32>),
}

/// Highlights where a dragged window will land: a rounded rectangle washed
/// with an accent color and outlined in it, gliding from one drop target
/// to the next.
///
/// It is in front of every window, the dragged one included, which often
/// covers most of the place it lands in. Its window covers the whole
/// monitor the target is on, so the rectangle can glide anywhere on it
/// while the window stays put.
pub struct NativeDropIndicator {
  /// The indicator's visual tree. Declared before `window`: fields drop
  /// in declaration order, and the tree must go before the `HWND` it is
  /// rooted to.
  composition: DropIndicatorVisual,

  window: OverlayWindow,

  /// Monitor rect the window covers.
  viewport: Rect,

  /// Where the rectangle was last sent, relative to `viewport`.
  target: Option<Rect>,
}

impl NativeDropIndicator {
  /// Creates the indicator, hidden, for a monitor at `viewport`.
  pub fn create(
    viewport: &Rect,
    style: &DropIndicatorStyle,
  ) -> crate::Result<Self> {
    let window = OverlayWindow::create(
      OverlayKind::DropIndicator,
      viewport,
      HWND(0),
    )?;
    let composition =
      DropIndicatorVisual::create(window.hwnd(), viewport, style)?;

    Ok(Self {
      composition,
      window,
      viewport: viewport.clone(),
      target: None,
    })
  }

  #[must_use]
  pub fn is_visible(&self) -> bool {
    self.window.is_visible()
  }

  /// Shows the indicator at `rect` on the monitor at `viewport`, for a
  /// drag of `dragged`. Glides there when already shown on that monitor.
  pub fn show(&mut self, rect: &Rect, viewport: &Rect, dragged: HWND) {
    let target = rect.translate_to_coordinates(
      rect.x() - viewport.x(),
      rect.y() - viewport.y(),
    );

    if self.window.is_visible() && &self.viewport == viewport {
      let is_moving = self.target.as_ref() != Some(&target);

      // Other windows are raised during a drag too, the dragged one first
      // of all.
      if is_moving || is_above(dragged, self.window.hwnd()) {
        if let Err(err) = self.window.place_on_top(viewport) {
          tracing::warn!("Drop indicator raise failed: {err}");
        }
      }

      if is_moving {
        if let Err(err) = self.composition.glide_to(&target) {
          tracing::warn!("Drop indicator glide failed: {err}");
        }
        self.target = Some(target);
      }
      return;
    }

    // Revealed, or moved to another monitor, while hidden: the window and
    // its tree commit on their own schedules, and a cleared tree shows
    // nothing whichever lands first.
    self.window.hide();

    if let Err(err) = self
      .composition
      .clear()
      .and_then(|()| self.composition.set_viewport(viewport))
      .and_then(|()| self.composition.jump_to(&target))
    {
      tracing::warn!("Drop indicator placement failed: {err}");
      return;
    }

    if let Err(err) = self.window.place_on_top(viewport) {
      tracing::warn!("{err}");
      return;
    }

    if let Err(err) = self.composition.fade_in() {
      tracing::warn!("Drop indicator fade in failed: {err}");
    }

    self.viewport = viewport.clone();
    self.target = Some(target);
  }

  /// Updates how the rectangle looks, and how it moves from now on.
  pub fn set_style(&mut self, style: &DropIndicatorStyle) {
    if let Err(err) = self
      .composition
      .set_color(style.color)
      .and_then(|()| {
        self.composition.set_corner_radius(style.corner_radius)
      })
      .and_then(|()| self.composition.set_motion(&style.motion))
    {
      tracing::warn!("Drop indicator style update failed: {err}");
    }
  }

  /// Hides the indicator. No-op when already hidden.
  pub fn hide(&mut self) {
    if !self.window.is_visible() {
      return;
    }

    self.window.hide();
    self.target = None;

    if let Err(err) = self.composition.clear() {
      tracing::warn!("Drop indicator clear failed: {err}");
    }
  }
}
