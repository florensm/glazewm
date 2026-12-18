//! One window on a card: its live capture, where it sits on its
//! workspace, faded in as the capture's first frame lands, or shown by a
//! DWM thumbnail until then; and its border, as the WM draws it.

use std::rc::Rc;

use windows::{
  core::{h, ComInterface, HSTRING},
  Foundation::Numerics::{Vector2, Vector3},
  Win32::Foundation::{HWND, RECT},
  UI::Composition::{
    CompositionColorBrush, CompositionPropertySet,
    CompositionRoundedRectangleGeometry, CompositionSpriteShape,
    CompositionSurfaceBrush, Compositor, ContainerVisual, ShapeVisual,
    SpriteVisual,
  },
};

use super::{
  captures::Feed,
  motion::{size, Spring, SpringFeel},
};
use crate::{
  dwm_thumbnail::{clip_rects, Look, Thumbnail},
  platform_impl::composition::{to_ui_color, with_composition_thread},
  window_class, Color, OverviewBorder, Rect,
};

/// How opaque a window stays on its card while dragged off it.
const LIFTED_OPACITY: f32 = 0.35;

/// The grey laid over a miss.
const VEIL: Color = Color {
  r: 128,
  g: 128,
  b: 128,
  a: 255,
};

/// How a miss fades: without overshoot, in about a sixth of a second.
const MISS_SPRING: SpringFeel = SpringFeel {
  damping: 1.0,
  period: std::time::Duration::from_millis(30),
};

/// A window's visual on a card: a sprite and its border on each of its
/// faces' content, all reading one set of properties.
pub(super) struct WindowVisual {
  hwnd: isize,

  /// Its copy on each face.
  copies: Vec<WindowCopy>,

  /// `Alpha`, `Lift`, `Miss`, `MissFade`, `MissVeil` and `Stand`, which
  /// every copy's opacity reads.
  props: CompositionPropertySet,

  /// Every copy's border's color.
  border_brush: CompositionColorBrush,

  /// Its border while not selected, and while selected.
  borders: [Option<OverviewBorder>; 2],
  is_selected: bool,

  /// Whether its thumbnail shows it, which its border then shows with.
  is_standing_in: bool,

  /// Kept running while shown.
  feed: Rc<Feed>,

  /// Where it is, in its card's content's pixels, and how opaque.
  rect: Rect,
  alpha: f32,

  /// Its corners' radius, as Windows rounds the window's.
  corner_radius: f32,

  /// Shows the window until its capture's first frame lands.
  thumbnail: Option<Thumbnail>,

  /// From 0 to 1 as a search misses it, greying and fading it.
  miss: Spring,

  /// Whether a search hides it altogether.
  is_gone: bool,
}

/// A window's sprite and border on one face, and the face's content they
/// are on.
struct WindowCopy {
  sprite: SpriteVisual,
  /// The sprite's clip, rounding its corners.
  corners: CompositionRoundedRectangleGeometry,
  border: ShapeVisual,
  shape: CompositionSpriteShape,
  geometry: CompositionRoundedRectangleGeometry,
  parent: ContainerVisual,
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
    let (props, miss, border_brush) =
      with_composition_thread(move |compositor, _| {
        let props = compositor.CreatePropertySet()?;
        props.InsertScalar(h!("Alpha"), 1.0)?;
        props.InsertScalar(h!("Lift"), 1.0)?;
        props.InsertScalar(h!("Stand"), 0.0)?;
        props.InsertScalar(h!("MissFade"), 0.0)?;
        props.InsertScalar(h!("MissVeil"), 0.0)?;
        let miss =
          Spring::bind(&compositor, &props, "Miss", MISS_SPRING, 0.01)?;
        Ok((props, miss, compositor.CreateColorBrush()?))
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
      border_brush,
      borders: [None; 2],
      is_selected: false,
      is_standing_in: false,
      feed,
      rect: Rect::from_xy(0, 0, 0, 0),
      alpha: 1.0,
      corner_radius: 0.0,
      thumbnail,
      miss,
      is_gone: false,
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
    let (brush, ready, props, border_brush) = (
      self.feed.brush().clone(),
      self.feed.ready().clone(),
      self.props.clone(),
      self.border_brush.clone(),
    );
    let parents = parents.to_vec();
    self.copies = with_composition_thread(move |compositor, _| {
      parents
        .into_iter()
        .map(|parent| {
          copy(&compositor, &brush, &ready, &props, &border_brush, parent)
        })
        .collect::<windows::core::Result<Vec<_>>>()
    })?;
    let rect = self.rect.clone();
    self.place(&rect, self.alpha)?;
    self.round_corners()?;
    self.draw_border()
  }

  /// Rounds its corners by `radius`, as Windows rounds the window's.
  pub fn set_corner_radius(&mut self, radius: f32) -> crate::Result<()> {
    let radius = radius.max(0.0);
    if (radius - self.corner_radius).abs() < f32::EPSILON {
      return Ok(());
    }
    self.corner_radius = radius;
    self.round_corners()
  }

  /// Takes `border` as its border while not selected, and
  /// `selected_border` while selected, as the WM draws them.
  pub fn set_borders(
    &mut self,
    border: Option<OverviewBorder>,
    selected_border: Option<OverviewBorder>,
  ) -> crate::Result<()> {
    let borders = [border, selected_border];
    if borders == self.borders {
      return Ok(());
    }
    self.borders = borders;
    self.draw_border()
  }

  /// Draws its border as the WM does for a focused window if
  /// `is_selected`, else as for the others.
  pub fn set_selected(&mut self, is_selected: bool) -> crate::Result<()> {
    if is_selected == self.is_selected {
      return Ok(());
    }
    self.is_selected = is_selected;
    self.draw_border()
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

  /// Shows it as a search's miss, `fade` of its opacity gone and `veil`
  /// grey, or brings it back.
  pub fn set_miss(
    &mut self,
    is_miss: bool,
    (fade, veil): (f32, f32),
  ) -> crate::Result<()> {
    self.props.InsertScalar(h!("MissFade"), fade)?;
    self.props.InsertScalar(h!("MissVeil"), veil)?;
    self.is_gone = is_miss && fade >= 1.0;
    self.miss.aim(if is_miss { 1.0 } else { 0.0 })
  }

  /// Whether a search hides it, so a click can't pick it.
  pub fn is_gone(&self) -> bool {
    self.is_gone
  }

  /// Where it is, in its card's content's pixels.
  pub fn rect(&self) -> &Rect {
    &self.rect
  }

  /// Puts it at `rect`, in its card's content's pixels, `alpha` opaque.
  #[allow(clippy::cast_precision_loss)]
  pub fn place(&mut self, rect: &Rect, alpha: f32) -> crate::Result<()> {
    let is_moved = *rect != self.rect;
    self.rect = rect.clone();
    self.alpha = alpha.clamp(0.0, 1.0);
    for copy in &self.copies {
      copy.sprite.SetOffset(Vector3 {
        X: rect.x() as f32,
        Y: rect.y() as f32,
        Z: 0.0,
      })?;
      copy
        .sprite
        .SetSize(size(rect.width() as f32, rect.height() as f32))?;
    }
    self.props.InsertScalar(h!("Alpha"), self.alpha)?;
    if is_moved {
      self.round_corners()?;
      self.draw_border()?;
    }
    Ok(())
  }

  /// Fits every copy's rounded clip to it.
  #[allow(clippy::cast_precision_loss)]
  fn round_corners(&self) -> crate::Result<()> {
    let (width, height) =
      (self.rect.width() as f32, self.rect.height() as f32);
    let radius = self.corner_radius.min(width.min(height) / 2.0).max(0.0);
    for copy in &self.copies {
      copy.corners.SetSize(size(width, height))?;
      copy.corners.SetCornerRadius(size(radius, radius))?;
    }
    Ok(())
  }

  /// Draws every copy's border as its look has it now, or hides it.
  #[allow(clippy::cast_precision_loss)]
  fn draw_border(&self) -> crate::Result<()> {
    let border = self.borders[usize::from(self.is_selected)];
    let Some(border) = border else {
      for copy in &self.copies {
        copy.border.SetIsVisible(false)?;
      }
      return Ok(());
    };

    let place = BorderPlace::new(&border, &self.rect);
    self.border_brush.SetColor(to_ui_color(border.color))?;
    for copy in &self.copies {
      copy.border.SetOffset(Vector3 {
        X: place.offset.0,
        Y: place.offset.1,
        Z: 0.0,
      })?;
      copy.border.SetSize(size(place.size.0, place.size.1))?;
      copy.shape.SetStrokeThickness(place.thickness)?;
      copy.geometry.SetOffset(Vector2 {
        X: place.inset,
        Y: place.inset,
      })?;
      copy
        .geometry
        .SetSize(size(place.stroke.0, place.stroke.1))?;
      copy
        .geometry
        .SetCornerRadius(size(place.radius, place.radius))?;
      copy.border.SetIsVisible(true)?;
    }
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
      self.stand_in(false);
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
      self.stand_in(false);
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
    self.stand_in(true);
    true
  }

  /// Shows its border with its thumbnail while that stands in for the
  /// capture, which hasn't a frame yet.
  fn stand_in(&mut self, is_standing_in: bool) {
    if is_standing_in == self.is_standing_in {
      return;
    }
    self.is_standing_in = is_standing_in;
    let stand = if is_standing_in { 1.0 } else { 0.0 };
    if let Err(err) = self.props.InsertScalar(h!("Stand"), stand) {
      tracing::debug!("Failed to show a window's border: {err}");
    }
  }

  /// Adds each copy on top of its parent's visuals, which must not hold
  /// it, its border over it.
  pub fn attach(&self) -> crate::Result<()> {
    for copy in &self.copies {
      let children = copy.parent.Children()?;
      children.InsertAtTop(&copy.sprite)?;
      children.InsertAtTop(&copy.border)?;
    }
    Ok(())
  }

  /// Takes every copy off its parent.
  fn detach(&mut self) {
    for copy in self.copies.drain(..) {
      if let Ok(children) = copy.parent.Children() {
        let _ = children.Remove(&copy.sprite);
        let _ = children.Remove(&copy.border);
      }
    }
  }
}

impl Drop for WindowVisual {
  fn drop(&mut self) {
    self.detach();
  }
}

/// A copy on `parent`, not yet added to it: a sprite of `brush` and its
/// border, stroked with `border_brush`, hidden. The sprite fades in by
/// `ready` and by `props`' `Alpha`, `Lift` and `Miss`, a grey veil over it
/// as `Miss` rises; the border fades with it, or with `Stand` while a
/// thumbnail shows the window. Must run on the composition thread.
fn copy(
  compositor: &Compositor,
  brush: &CompositionSurfaceBrush,
  ready: &CompositionPropertySet,
  props: &CompositionPropertySet,
  border_brush: &CompositionColorBrush,
  parent: ContainerVisual,
) -> windows::core::Result<WindowCopy> {
  let fade = |visual: &windows::UI::Composition::Visual, shown: &str| {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(format!(
        "{shown} * s.Alpha * s.Lift * (1 - s.Miss * s.MissFade)"
      )),
    )?;
    animation.SetReferenceParameter(h!("f"), ready)?;
    animation.SetReferenceParameter(h!("s"), props)?;
    visual.StartAnimation(h!("Opacity"), &animation)
  };

  let sprite = compositor.CreateSpriteVisual()?;
  sprite.SetBrush(brush)?;
  fade(&sprite.cast()?, "f.Ready")?;
  let corners = compositor.CreateRoundedRectangleGeometry()?;
  sprite
    .SetClip(&compositor.CreateGeometricClipWithGeometry(&corners)?)?;

  // Grey laid over a miss, washing its colors out.
  let veil = compositor.CreateSpriteVisual()?;
  veil.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
  veil
    .SetBrush(&compositor.CreateColorBrushWithColor(to_ui_color(VEIL))?)?;
  let wash = compositor
    .CreateExpressionAnimationWithExpression(h!("s.Miss * s.MissVeil"))?;
  wash.SetReferenceParameter(h!("s"), props)?;
  veil.StartAnimation(h!("Opacity"), &wash)?;
  sprite.Children()?.InsertAtTop(&veil)?;

  let geometry = compositor.CreateRoundedRectangleGeometry()?;
  let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
  shape.SetStrokeBrush(border_brush)?;
  let border = compositor.CreateShapeVisual()?;
  border.Shapes()?.Append(&shape)?;
  border.SetIsVisible(false)?;
  fade(&border.cast()?, "Max(f.Ready, s.Stand)")?;

  Ok(WindowCopy {
    sprite,
    corners,
    border,
    shape,
    geometry,
    parent,
  })
}

/// Where a window's border goes, in its card's content's pixels: a ring
/// from `width` past the window's edge to `overlap` inside it, as the
/// WM's border overlay draws it.
#[derive(Debug, PartialEq)]
struct BorderPlace {
  /// The border visual's top-left and size: the ring's outer edge.
  offset: (f32, f32),
  size: (f32, f32),

  /// The stroke's width, and its middle line's inset from the outer
  /// edge, size and corner radius.
  thickness: f32,
  inset: f32,
  stroke: (f32, f32),
  radius: f32,
}

impl BorderPlace {
  #[allow(clippy::cast_precision_loss)]
  fn new(border: &OverviewBorder, rect: &Rect) -> Self {
    let (x, y, width, height) = (
      rect.x() as f32,
      rect.y() as f32,
      rect.width() as f32,
      rect.height() as f32,
    );
    let outset = border.width;
    let size = (width + 2.0 * outset, height + 2.0 * outset);
    // Never past the window's middle.
    let thickness = (border.width + border.overlap)
      .min(outset + width.min(height) / 2.0)
      .max(0.0);
    let inset = thickness / 2.0;

    Self {
      offset: (x - outset, y - outset),
      size,
      thickness,
      inset,
      stroke: (
        (size.0 - thickness).max(0.0),
        (size.1 - thickness).max(0.0),
      ),
      radius: (border.corner_radius - inset).max(0.0),
    }
  }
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

#[cfg(test)]
mod tests {
  use super::BorderPlace;
  use crate::{Color, OverviewBorder, Rect};

  fn border(
    width: f32,
    overlap: f32,
    corner_radius: f32,
  ) -> OverviewBorder {
    OverviewBorder {
      color: Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
      },
      width,
      overlap,
      corner_radius,
    }
  }

  /// The ring reaches `width` past the window, and `overlap` inside it,
  /// its stroke centered between the two.
  #[test]
  fn a_border_rings_its_window_as_the_overlay_does() {
    let rect = Rect::from_xy(100, 50, 800, 600);
    let place = BorderPlace::new(&border(2.0, 1.0, 8.0), &rect);

    assert_eq!(place.offset, (98.0, 48.0));
    assert_eq!(place.size, (804.0, 604.0));
    assert!((place.thickness - 3.0).abs() < f32::EPSILON);
    assert!((place.inset - 1.5).abs() < f32::EPSILON);
    assert_eq!(place.stroke, (801.0, 601.0));
    assert!((place.radius - 6.5).abs() < f32::EPSILON);
  }

  #[test]
  fn a_border_never_reaches_past_a_tiny_windows_middle() {
    let rect = Rect::from_xy(0, 0, 4, 4);
    let place = BorderPlace::new(&border(2.0, 10.0, 0.0), &rect);

    assert!((place.thickness - 4.0).abs() < f32::EPSILON);
    assert_eq!(place.radius, 0.0);
  }
}
