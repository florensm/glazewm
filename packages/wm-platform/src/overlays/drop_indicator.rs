use std::time::Duration;

use windows::Win32::Foundation::HWND;

use crate::{
  companion::is_above,
  overlays::window::{OverlayKind, OverlayWindow},
  platform_impl::composition::{
    DropIndicatorGlassVisual, DropIndicatorVisual,
  },
  transparency_effects::transparency_effects_enabled,
  window_class::last_of_run,
  Color, Rect,
};

/// How a drop indicator looks and moves.
#[derive(Clone, Debug)]
pub struct DropIndicatorStyle {
  /// What it is faintly filled with.
  pub color: Color,

  pub border_color: Color,

  /// Width of the border along the inside of its edge, or `0` for none.
  pub border_width: i32,

  pub corner_radius: f32,

  /// Whether it blurs the windows it goes over, where Windows can.
  pub blur: bool,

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

/// Highlights where a dragged window will land: a rounded rectangle,
/// faintly filled and with a border, gliding from one drop target to the
/// next, with the windows it goes over blurred.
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

  /// The blur; `None` to do without.
  glass: Option<Glass>,

  /// Whether Windows is known to have no blur for it, e.g. before Windows
  /// 11, so it isn't tried again for every drag.
  lacks_glass: bool,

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

    let mut indicator = Self {
      composition,
      window,
      glass: None,
      lacks_glass: false,
      viewport: viewport.clone(),
      target: None,
    };
    indicator.set_blur(style.blur);

    Ok(indicator)
  }

  #[must_use]
  pub fn is_visible(&self) -> bool {
    self.window.is_visible()
  }

  /// Shows the indicator at `rect` on the monitor at `viewport`, for a
  /// drag of `dragged`, whose overlays and tab bar are `chrome`. Glides
  /// there when already shown on that monitor.
  pub fn show(
    &mut self,
    rect: &Rect,
    viewport: &Rect,
    dragged: HWND,
    chrome: &[HWND],
  ) {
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

      if let Some(glass) = &mut self.glass {
        glass.restack(dragged, chrome);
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
    self.hide_windows();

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

    if let Some(glass) = &mut self.glass {
      glass.show(viewport, dragged, chrome);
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
      .set_look(style)
      .and_then(|()| self.composition.set_motion(&style.motion))
    {
      tracing::warn!("Drop indicator style update failed: {err}");
    }

    self.set_blur(style.blur);
  }

  /// Adds or removes the blur, which it does without where Windows has
  /// none to give.
  fn set_blur(&mut self, is_wanted: bool) {
    if !is_wanted || self.lacks_glass || !transparency_effects_enabled() {
      self.glass = None;
      return;
    }

    if self.glass.is_none() {
      match Glass::create(&self.composition, &self.viewport) {
        Ok(glass) => self.glass = Some(glass),
        Err(err) => {
          tracing::info!("Drop indicator does without a blur: {err}");
          self.lacks_glass = true;
        }
      }
    }
  }

  /// Hides the indicator. No-op when already hidden.
  pub fn hide(&mut self) {
    if !self.window.is_visible() {
      return;
    }

    self.hide_windows();
    self.target = None;

    if let Err(err) = self.composition.clear() {
      tracing::warn!("Drop indicator clear failed: {err}");
    }
  }

  fn hide_windows(&mut self) {
    self.window.hide();

    if let Some(glass) = &mut self.glass {
      glass.window.hide();
    }
  }
}

/// The blur of the windows a drop indicator goes over, as under Windows'
/// own snap preview.
///
/// It blurs whatever is behind its window, so it has one of its own, right
/// behind the dragged window. On the indicator's, in front of everything,
/// it would blur the dragged window too.
struct Glass {
  /// Declared before `window`, as the indicator's own tree is.
  _composition: DropIndicatorGlassVisual,

  window: OverlayWindow,
}

impl Glass {
  /// Creates the blur of `indicator`, hidden, for a monitor at `viewport`.
  fn create(
    indicator: &DropIndicatorVisual,
    viewport: &Rect,
  ) -> crate::Result<Self> {
    let window = OverlayWindow::create(
      OverlayKind::DropIndicatorGlass,
      viewport,
      HWND(0),
    )?;
    window.enable_host_backdrop()?;

    Ok(Self {
      _composition: indicator.create_glass(window.hwnd())?,
      window,
    })
  }

  /// Shows it on the monitor at `viewport`, right behind `dragged` and its
  /// `chrome`.
  fn show(&mut self, viewport: &Rect, dragged: HWND, chrome: &[HWND]) {
    // Hidden still, as joining the always-on-top band puts it at the top
    // of that for a moment.
    self.put_behind(dragged, chrome);
    self.window.place(viewport, last_of_run(dragged, chrome));
  }

  /// Puts it back there if other windows got in between, e.g. as `dragged`
  /// was raised.
  fn restack(&mut self, dragged: HWND, chrome: &[HWND]) {
    // Left hidden if it couldn't be put there in the first place.
    if self.window.is_visible() {
      self.put_behind(dragged, chrome);
    }
  }

  fn put_behind(&mut self, dragged: HWND, chrome: &[HWND]) {
    let anchor = last_of_run(dragged, chrome);

    if let Err(err) = self.window.sync_z_order(anchor, false) {
      tracing::debug!("Drop indicator glass restack failed: {err}");
    }
  }
}
