//! One window on a card: its live capture, where it sits on its
//! workspace, faded in as the capture's first frame lands, or shown by a
//! DWM thumbnail until then.

use std::rc::Rc;

use windows::{
  core::{h, HSTRING},
  Foundation::Numerics::{Vector2, Vector3},
  Win32::Foundation::{HWND, RECT},
  UI::Composition::{
    CompositionPropertySet, CompositionSurfaceBrush, Compositor,
    ContainerVisual, SpriteVisual,
  },
};

use super::{
  captures::Feed,
  motion::{size, Spring, SpringFeel},
};
use crate::{
  dwm_thumbnail::{clip_rects, Look, Thumbnail},
  platform_impl::composition::{to_ui_color, with_composition_thread},
  window_class, Color, Rect,
};

/// How opaque a window stays on its card while dragged off it.
const LIFTED_OPACITY: f32 = 0.35;

/// How opaque a search's miss stays.
const MISS_OPACITY: f32 = 0.35;

/// The grey laid over a miss, and how opaque.
const VEIL: Color = Color {
  r: 128,
  g: 128,
  b: 128,
  a: 255,
};
const VEIL_OPACITY: f32 = 0.55;

/// How a miss fades: without overshoot, in about a sixth of a second.
const MISS_SPRING: SpringFeel = SpringFeel {
  damping: 1.0,
  period: std::time::Duration::from_millis(30),
};

/// A window's visual on a card: a sprite on each of its faces' content,
/// all reading one set of properties.
pub(super) struct WindowVisual {
  hwnd: isize,

  /// Its sprite on each face, and the face's content it is on.
  copies: Vec<(SpriteVisual, ContainerVisual)>,

  /// `Alpha`, `Lift` and `Miss`, which every copy's opacity reads.
  props: CompositionPropertySet,

  /// Kept running while shown.
  feed: Rc<Feed>,

  /// Where it is, in its card's content's pixels, and how opaque.
  rect: Rect,
  alpha: f32,

  /// Shows the window until its capture's first frame lands.
  thumbnail: Option<Thumbnail>,

  /// From 0 to 1 as a search misses it, greying and fading it.
  miss: Spring,
}

impl WindowVisual {
  /// A visual of `feed`, window `hwnd`'s capture, for each of `parents`,
  /// not yet added to them. Until the capture's first frame, a DWM
  /// thumbnail on `thumbnail_on`, if given, shows the window instead.
  pub fn create(
    hwnd: isize,
    feed: Rc<Feed>,
    parents: &[ContainerVisual],
    thumbnail_on: Option<HWND>,
  ) -> crate::Result<Self> {
    let (props, miss) = with_composition_thread(move |compositor, _| {
      let props = compositor.CreatePropertySet()?;
      props.InsertScalar(h!("Alpha"), 1.0)?;
      props.InsertScalar(h!("Lift"), 1.0)?;
      let miss =
        Spring::bind(&compositor, &props, "Miss", MISS_SPRING, 0.01)?;
      Ok((props, miss))
    })?;

    // Hidden until placed.
    let thumbnail =
      thumbnail_on.filter(|_| !feed.has_frame()).and_then(|dest| {
        Thumbnail::register_held(dest, HWND(hwnd), Look::default(), false)
      });

    let mut visual = Self {
      hwnd,
      copies: Vec::new(),
      props,
      feed,
      rect: Rect::from_xy(0, 0, 0, 0),
      alpha: 1.0,
      thumbnail,
      miss,
    };
    visual.set_parents(parents)?;
    Ok(visual)
  }

  /// Puts a copy of it on each of `parents` in place of those it had, not
  /// yet added to them, where it was.
  pub fn set_parents(
    &mut self,
    parents: &[ContainerVisual],
  ) -> crate::Result<()> {
    self.detach();
    let (brush, ready, props) = (
      self.feed.brush().clone(),
      self.feed.ready().clone(),
      self.props.clone(),
    );
    let count = parents.len();
    let sprites = with_composition_thread(move |compositor, _| {
      (0..count)
        .map(|_| copy(&compositor, &brush, &ready, &props))
        .collect::<windows::core::Result<Vec<_>>>()
    })?;
    self.copies =
      sprites.into_iter().zip(parents.iter().cloned()).collect();
    let rect = self.rect.clone();
    self.place(&rect, self.alpha)
  }

  pub fn hwnd(&self) -> isize {
    self.hwnd
  }

  /// Shows it faint while dragged off its card, or whole again.
  pub fn set_lifted(&self, is_lifted: bool) -> crate::Result<()> {
    let lift = if is_lifted { LIFTED_OPACITY } else { 1.0 };
    self.props.InsertScalar(h!("Lift"), lift)?;
    Ok(())
  }

  /// The capture it shows.
  pub fn feed(&self) -> &Rc<Feed> {
    &self.feed
  }

  /// Greys and fades it out as a search's miss, or brings it back.
  pub fn set_miss(&self, is_miss: bool) -> crate::Result<()> {
    self.miss.aim(if is_miss { 1.0 } else { 0.0 })
  }

  /// Where it is, in its card's content's pixels.
  pub fn rect(&self) -> &Rect {
    &self.rect
  }

  /// Puts it at `rect`, in its card's content's pixels, `alpha` opaque.
  #[allow(clippy::cast_precision_loss)]
  pub fn place(&mut self, rect: &Rect, alpha: f32) -> crate::Result<()> {
    self.rect = rect.clone();
    self.alpha = alpha.clamp(0.0, 1.0);
    for (sprite, _) in &self.copies {
      sprite.SetOffset(Vector3 {
        X: rect.x() as f32,
        Y: rect.y() as f32,
        Z: 0.0,
      })?;
      sprite.SetSize(size(rect.width() as f32, rect.height() as f32))?;
    }
    self.props.InsertScalar(h!("Alpha"), self.alpha)?;
    Ok(())
  }

  /// Moves its thumbnail to `to_screen` of where it is, cut to `clip`,
  /// `opacity` opaque; hidden for `None`, e.g. while its card is turned.
  /// Lets the thumbnail go once the capture has a frame. Returns whether
  /// it still has one.
  #[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
  )]
  pub fn place_thumbnail(
    &mut self,
    to_screen: Option<&dyn Fn(f32, f32) -> (f32, f32)>,
    clip: &RECT,
    opacity: f32,
  ) -> bool {
    let Some(thumbnail) = &mut self.thumbnail else {
      return false;
    };
    if self.feed.has_frame() {
      // Shown at once: the thumbnail showed the window until now.
      self.feed.show_ready();
      self.thumbnail = None;
      return false;
    }

    let rect = &self.rect;
    let placed = to_screen.zip(visible_frame(HWND(self.hwnd))).and_then(
      |(to_screen, source)| {
        let (left, top) = to_screen(rect.x() as f32, rect.y() as f32);
        let (right, bottom) = to_screen(
          (rect.x() + rect.width()) as f32,
          (rect.y() + rect.height()) as f32,
        );
        let dest = RECT {
          left: left.round() as i32,
          top: top.round() as i32,
          right: right.round() as i32,
          bottom: bottom.round() as i32,
        };
        clip_rects(source, dest, clip)
      },
    );

    let Some((source, dest)) = placed else {
      thumbnail.hide();
      return true;
    };
    let result = thumbnail.set(Look {
      source: Some(source),
      dest,
      opacity: (opacity * self.alpha * 255.0).round().clamp(0.0, 255.0)
        as u8,
      visible: true,
    });
    if let Err(err) = result {
      tracing::debug!("Failed to place a thumbnail: {err}");
    }
    true
  }

  /// Adds each copy on top of its parent's visuals, which must not hold
  /// it.
  pub fn attach(&self) -> crate::Result<()> {
    for (sprite, parent) in &self.copies {
      parent.Children()?.InsertAtTop(sprite)?;
    }
    Ok(())
  }

  /// Takes every copy off its parent.
  fn detach(&mut self) {
    for (sprite, parent) in self.copies.drain(..) {
      if let Ok(children) = parent.Children() {
        let _ = children.Remove(&sprite);
      }
    }
  }
}

impl Drop for WindowVisual {
  fn drop(&mut self) {
    self.detach();
  }
}

/// A sprite of `brush`, faded in by `ready` and by `props`' `Alpha`,
/// `Lift` and `Miss`, a grey veil over it as `Miss` rises. Must run on the
/// composition thread.
fn copy(
  compositor: &Compositor,
  brush: &CompositionSurfaceBrush,
  ready: &CompositionPropertySet,
  props: &CompositionPropertySet,
) -> windows::core::Result<SpriteVisual> {
  let sprite = compositor.CreateSpriteVisual()?;
  sprite.SetBrush(brush)?;
  let fade = compositor.CreateExpressionAnimationWithExpression(
    &HSTRING::from(format!(
      "f.Ready * s.Alpha * s.Lift * (1 - s.Miss * {})",
      1.0 - MISS_OPACITY
    )),
  )?;
  fade.SetReferenceParameter(h!("f"), ready)?;
  fade.SetReferenceParameter(h!("s"), props)?;
  sprite.StartAnimation(h!("Opacity"), &fade)?;

  // Grey laid over a miss, washing its colors out.
  let veil = compositor.CreateSpriteVisual()?;
  veil.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
  veil
    .SetBrush(&compositor.CreateColorBrushWithColor(to_ui_color(VEIL))?)?;
  let wash = compositor.CreateExpressionAnimationWithExpression(
    &HSTRING::from(format!("s.Miss * {VEIL_OPACITY}")),
  )?;
  wash.SetReferenceParameter(h!("s"), props)?;
  veil.StartAnimation(h!("Opacity"), &wash)?;
  sprite.Children()?.InsertAtTop(&veil)?;
  Ok(sprite)
}

/// `hwnd`'s visible frame, without its invisible resize borders, in the
/// window's own coordinates.
fn visible_frame(hwnd: HWND) -> Option<RECT> {
  let (bounds, frame) = window_class::bounds_and_frame(hwnd)?;
  let visible = RECT {
    left: frame.left - bounds.left,
    top: frame.top - bounds.top,
    right: frame.right - bounds.left,
    bottom: frame.bottom - bounds.top,
  };
  (visible.right > visible.left && visible.bottom > visible.top)
    .then_some(visible)
}
