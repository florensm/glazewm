//! One window on a card: its live capture, where it sits on its
//! workspace, faded in as the capture's first frame lands, or shown by a
//! DWM thumbnail until then; and its border, as the WM draws it.

use std::rc::Rc;

use windows::{
  core::{h, ComInterface, HSTRING},
  Foundation::Numerics::{Vector2, Vector3},
  Win32::Foundation::{HWND, RECT},
  UI::Composition::{
    CompositionBrush, CompositionColorBrush, CompositionPropertySet,
    CompositionRoundedRectangleGeometry, CompositionSpriteShape,
    Compositor, ContainerVisual, ShapeVisual, SpriteVisual,
  },
};

use super::{
  badge::{badge_place, Badge, BadgeLook},
  captures::Feed,
  motion::{size, CardProps, Spring, SpringFeel},
};
use crate::{
  dwm_thumbnail::{clip_rects, Look, Thumbnail},
  platform_impl::composition::{to_ui_color, with_composition_thread},
  text::Fonts,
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

/// A window's scale: `Shrink` on its card, whole on the desktop.
const ON_CARD_SCALE: &str = "Vector3(\
  s.Shrink.X + (1 - s.Shrink.X) * p.Real, \
  s.Shrink.Y + (1 - s.Shrink.Y) * p.Real, 1)";

/// A window's corners: `CardRadius` on its card, `Radius` on the desktop.
const ON_CARD_CORNER: &str =
  "Vector2(1, 1) * (s.Radius + (s.CardRadius - s.Radius) * (1 - p.Real))";

/// Its border's corners, the same way.
const ON_CARD_BORDER_CORNER: &str = "Vector2(1, 1) * \
  (s.BorderRadius + (s.CardBorderRadius - s.BorderRadius) * (1 - p.Real))";

/// A tile's opacity: as the window fades, and gone on the desktop, where
/// the window shows as it is.
const TILE_OPACITY: &str =
  "s.Alpha * s.Lift * (1 - s.Miss * s.MissFade) * (1 - p.Real)";

/// Its badge's opacity: as the window fades, and gone on the desktop.
const BADGE_OPACITY: &str =
  "s.Alpha * s.Lift * (1 - s.Miss * s.MissFade) * (1 - p.Real)";

/// How windows look on a screen's cards besides as on the desktop, as
/// `OverviewCardWindows` has it. Lengths are screen pixels on the card.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct WindowLook {
  /// Space a window gives up all round.
  pub gap: f32,

  /// Radius of its corners; `None` as Windows rounds them.
  pub corner_radius: Option<f32>,

  pub badge: Option<BadgeLook>,

  /// A tile of this color in place of its capture, if set.
  pub tile: Option<Color>,

  /// How minimized windows look; `None` if they never show.
  pub minimized: Option<MinimizedLook>,
}

impl WindowLook {
  /// How a minimized window looks, which can't be captured: a tile with
  /// its app's icon and title. `None` if minimized windows never show.
  pub fn of_minimized(&self) -> Option<Self> {
    let minimized = self.minimized.as_ref()?;
    Some(Self {
      badge: Some(minimized.badge.clone()),
      tile: Some(minimized.tile),
      minimized: None,
      ..self.clone()
    })
  }
}

/// How minimized windows show on cards.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MinimizedLook {
  /// Whether they show only while a search finds them.
  pub is_found_only: bool,

  pub tile: Color,
  pub badge: BadgeLook,
}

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

  /// The card it is on, whose `Real` its look on the card fades with.
  card: CardProps,

  /// How it looks on its card, and the card's scale, from the content's
  /// pixels to its own.
  look: WindowLook,
  fit_scale: f32,

  title: String,

  /// Its icon and title, made once it first shows them.
  badge: Option<Badge>,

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
  badge: SpriteVisual,
  parent: ContainerVisual,
}

/// What every copy of a window draws with, shared between them.
struct Brushes {
  window: CompositionBrush,

  /// Whether `window` is a tile, which shows on the card only: on the
  /// desktop, the window itself shows.
  is_tile: bool,
  /// The capture's `Ready`.
  ready: CompositionPropertySet,
  /// The window's own properties.
  props: CompositionPropertySet,
  border: CompositionColorBrush,
  card: CardProps,
}

impl WindowVisual {
  /// A visual of `feed`, window `hwnd`'s capture, for each of `parents`
  /// on `card`, not yet added to them. Until the capture's first frame, a
  /// DWM thumbnail on `thumbnail_on`, if given, shows the window instead.
  pub fn create(
    hwnd: isize,
    feed: Rc<Feed>,
    card: &CardProps,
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
        props.InsertVector2(h!("Shrink"), Vector2 { X: 1.0, Y: 1.0 })?;
        for radius in
          ["Radius", "CardRadius", "BorderRadius", "CardBorderRadius"]
        {
          props.InsertScalar(&HSTRING::from(radius), 0.0)?;
        }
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
      card: card.clone(),
      look: WindowLook::default(),
      fit_scale: 1.0,
      title: String::new(),
      badge: None,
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
    let brushes = Brushes {
      window: self.feed.brush().clone(),
      is_tile: self.feed.is_tile(),
      ready: self.feed.ready().clone(),
      props: self.props.clone(),
      border: self.border_brush.clone(),
      card: self.card.clone(),
    };
    let parents = parents.to_vec();
    self.copies = with_composition_thread(move |compositor, _| {
      parents
        .into_iter()
        .map(|parent| copy(&compositor, &brushes, parent))
        .collect::<windows::core::Result<Vec<_>>>()
    })?;
    if let Some(badge) = &self.badge {
      for copy in &self.copies {
        copy.badge.SetBrush(badge.painting().brush())?;
      }
    }
    let rect = self.rect.clone();
    self.place(&rect, self.alpha)?;
    self.redraw()
  }

  /// Looks on its card as `look` has it, the card `fit_scale` of the
  /// content's size, with `title` in its badge.
  pub fn set_look(
    &mut self,
    look: &WindowLook,
    fit_scale: f32,
    title: &str,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let is_same = *look == self.look
      && (fit_scale - self.fit_scale).abs() < f32::EPSILON
      && title == self.title;
    if !is_same {
      self.look = look.clone();
      self.fit_scale = fit_scale.max(0.01);
      title.clone_into(&mut self.title);
      self.redraw()?;
    }
    // Its badge also fits its size, which may have changed; redrawn only
    // if it shows otherwise.
    self.show_badge(fonts)
  }

  /// Draws its badge again, for its icon that just arrived.
  pub fn redraw_badge(&mut self, fonts: &mut Fonts) {
    if let Some(badge) = &mut self.badge {
      badge.redraw(fonts);
    }
  }

  /// Rounds its corners by `radius`, as Windows rounds the window's.
  pub fn set_corner_radius(&mut self, radius: f32) -> crate::Result<()> {
    let radius = radius.max(0.0);
    if (radius - self.corner_radius).abs() < f32::EPSILON {
      return Ok(());
    }
    self.corner_radius = radius;
    self.redraw()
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
    self.redraw()
  }

  /// Draws its border as the WM does for a focused window if
  /// `is_selected`, else as for the others.
  pub fn set_selected(&mut self, is_selected: bool) -> crate::Result<()> {
    if is_selected == self.is_selected {
      return Ok(());
    }
    self.is_selected = is_selected;
    self.redraw()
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

  /// Hides it at once, as a search's miss with `Hide` misses.
  pub fn hide(&mut self) -> crate::Result<()> {
    self.props.InsertScalar(h!("MissFade"), 1.0)?;
    self.props.InsertScalar(h!("MissVeil"), 0.0)?;
    self.is_gone = true;
    self.miss.set(1.0)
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
      self.redraw()?;
      self.place_badge()?;
    }
    Ok(())
  }

  /// Fits its clip, border and look on the card to where it is now.
  fn redraw(&self) -> crate::Result<()> {
    let border = self.borders[usize::from(self.is_selected)];
    let shape = Shape::new(
      &self.rect,
      self.corner_radius,
      border.as_ref(),
      &self.look,
      self.fit_scale,
    );
    self.props.InsertVector2(
      h!("Shrink"),
      Vector2 {
        X: shape.shrink.0,
        Y: shape.shrink.1,
      },
    )?;
    for (name, value) in [
      ("Radius", shape.radius),
      ("CardRadius", shape.card_radius),
      ("BorderRadius", shape.border_radius),
      ("CardBorderRadius", shape.card_border_radius),
    ] {
      self.props.InsertScalar(&HSTRING::from(name), value)?;
    }

    #[allow(clippy::cast_precision_loss)]
    let (width, height) =
      (self.rect.width() as f32, self.rect.height() as f32);
    for copy in &self.copies {
      copy.corners.SetSize(size(width, height))?;
      copy.sprite.SetCenterPoint(Vector3 {
        X: width / 2.0,
        Y: height / 2.0,
        Z: 0.0,
      })?;
    }
    self.draw_border()
  }

  /// Draws its badge as its look has it, or hides it.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  fn show_badge(&mut self, fonts: &mut Fonts) -> crate::Result<()> {
    let Some(look) = self.look.badge.clone() else {
      return self.hide_badge();
    };
    if self.badge.is_none() {
      let badge = Badge::new()?;
      for copy in &self.copies {
        copy.badge.SetBrush(badge.painting().brush())?;
      }
      self.badge = Some(badge);
    }

    // Its window's width on the card, less a margin each side.
    let width = (self.rect.width() as f32 - 2.0 * self.inset())
      * self.fit_scale
      - 2.0 * badge_margin(&look);
    let drawn = self.badge.as_mut().and_then(|badge| {
      badge.draw(fonts, self.hwnd, &self.title, &look, width as i32)
    });
    if drawn.is_none() {
      return self.hide_badge();
    }
    self.place_badge()
  }

  /// Puts its badge where its look has it on the window.
  #[allow(clippy::cast_precision_loss)]
  fn place_badge(&self) -> crate::Result<()> {
    let (Some(look), Some(badge)) = (&self.look.badge, &self.badge) else {
      return Ok(());
    };
    let (width, height) = badge.painting().size();
    let per = 1.0 / self.fit_scale;
    let badge_size = (width as f32 * per, height as f32 * per);
    let inset = self.inset();
    let window = (
      self.rect.width() as f32 - 2.0 * inset,
      self.rect.height() as f32 - 2.0 * inset,
    );
    let (x, y) = badge_place(
      look.position,
      window,
      badge_size,
      badge_margin(look) * per,
    );
    for copy in &self.copies {
      copy.badge.SetOffset(Vector3 {
        X: self.rect.x() as f32 + inset + x,
        Y: self.rect.y() as f32 + inset + y,
        Z: 0.0,
      })?;
      copy.badge.SetSize(size(badge_size.0, badge_size.1))?;
      copy.badge.SetIsVisible(true)?;
    }
    Ok(())
  }

  fn hide_badge(&self) -> crate::Result<()> {
    for copy in &self.copies {
      copy.badge.SetIsVisible(false)?;
    }
    Ok(())
  }

  /// How far its look's gap brings its edges in, in the content's pixels.
  fn inset(&self) -> f32 {
    self.look.gap / self.fit_scale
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
      // Shrinks about its window's middle, as the window does.
      copy.border.SetCenterPoint(Vector3 {
        X: place.size.0 / 2.0,
        Y: place.size.1 / 2.0,
        Z: 0.0,
      })?;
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
      children.InsertAtTop(&copy.badge)?;
    }
    Ok(())
  }

  /// Takes every copy off its parent.
  fn detach(&mut self) {
    for copy in self.copies.drain(..) {
      if let Ok(children) = copy.parent.Children() {
        let _ = children.Remove(&copy.sprite);
        let _ = children.Remove(&copy.border);
        let _ = children.Remove(&copy.badge);
      }
    }
  }
}

impl Drop for WindowVisual {
  fn drop(&mut self) {
    self.detach();
  }
}

/// A copy on `parent`, not yet added to it: a sprite of the window's
/// capture, its border and its badge, hidden. The sprite fades in by the
/// capture's `Ready` and by the window's `Alpha`, `Lift` and `Miss`, a
/// grey veil over it as `Miss` rises; the border fades with it, or with
/// `Stand` while a thumbnail shows the window. Each takes its look on the
/// card as the card's `Real` falls. Must run on the composition thread.
fn copy(
  compositor: &Compositor,
  brushes: &Brushes,
  parent: ContainerVisual,
) -> windows::core::Result<WindowCopy> {
  let Brushes {
    window: brush,
    is_tile,
    ready,
    props,
    border: border_brush,
    card,
  } = brushes;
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
  if !*is_tile {
    fade(&sprite.cast()?, "f.Ready")?;
  }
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

  let on_card = |target: &windows::UI::Composition::CompositionObject,
                 property: &str,
                 expression: &str| {
    card.bind_window(compositor, target, property, expression, props)
  };
  on_card(&sprite.cast()?, "Scale", ON_CARD_SCALE)?;
  if *is_tile {
    on_card(&sprite.cast()?, "Opacity", TILE_OPACITY)?;
  }
  on_card(&border.cast()?, "Scale", ON_CARD_SCALE)?;
  on_card(&corners.cast()?, "CornerRadius", ON_CARD_CORNER)?;
  on_card(&geometry.cast()?, "CornerRadius", ON_CARD_BORDER_CORNER)?;

  let badge = compositor.CreateSpriteVisual()?;
  badge.SetIsVisible(false)?;
  on_card(&badge.cast()?, "Opacity", BADGE_OPACITY)?;

  Ok(WindowCopy {
    sprite,
    corners,
    border,
    shape,
    geometry,
    badge,
    parent,
  })
}

/// Space between a badge and its window's edge, in screen pixels.
fn badge_margin(look: &BadgeLook) -> f32 {
  look.size * 0.3
}

/// A window's shape on its card and on the desktop, in its card's
/// content's pixels.
#[derive(Debug, PartialEq)]
struct Shape {
  /// Its scale on the card, giving up its look's gap all round.
  shrink: (f32, f32),

  /// Its corners' radius on the desktop, and on the card before
  /// `shrink`, so it shows as its look has it.
  radius: f32,
  card_radius: f32,

  /// Its border's corners', the same way.
  border_radius: f32,
  card_border_radius: f32,
}

impl Shape {
  #[allow(clippy::cast_precision_loss)]
  fn new(
    rect: &Rect,
    corner_radius: f32,
    border: Option<&OverviewBorder>,
    look: &WindowLook,
    fit_scale: f32,
  ) -> Self {
    let (width, height) = (rect.width() as f32, rect.height() as f32);
    let per = 1.0 / fit_scale.max(0.01);
    let inset = look.gap.max(0.0) * per;
    let shrink = |side: f32| {
      if side > 0.0 {
        ((side - 2.0 * inset) / side).clamp(0.1, 1.0)
      } else {
        1.0
      }
    };
    let shrink = (shrink(width), shrink(height));
    let least = shrink.0.min(shrink.1);

    let half = (width.min(height) / 2.0).max(0.0);
    let radius = corner_radius.clamp(0.0, half);
    let on_card = look
      .corner_radius
      .map_or(radius, |radius| (radius.max(0.0) * per).min(half * least));

    let place =
      border.map(|border| (border, BorderPlace::new(border, rect)));
    let border_radius =
      place.as_ref().map_or(0.0, |(_, place)| place.radius);
    let card_border_radius = place.map_or(0.0, |(border, place)| {
      if look.corner_radius.is_some() {
        (on_card + border.width - place.inset).max(0.0)
      } else {
        border_radius
      }
    });

    Self {
      shrink,
      radius,
      card_radius: on_card / least,
      border_radius,
      card_border_radius: card_border_radius / least,
    }
  }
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
  use super::{BorderPlace, Shape, WindowLook};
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

  #[test]
  fn a_window_without_a_look_keeps_its_desktop_shape() {
    let rect = Rect::from_xy(0, 0, 800, 600);
    let shape = Shape::new(
      &rect,
      8.0,
      Some(&border(2.0, 1.0, 10.0)),
      &WindowLook::default(),
      0.25,
    );
    assert_eq!(shape.shrink, (1.0, 1.0));
    assert!((shape.card_radius - shape.radius).abs() < f32::EPSILON);
    assert!((shape.card_border_radius - 8.5).abs() < f32::EPSILON);
  }

  /// At a quarter size, a gap of 10 on the card is 40 of the window's
  /// own pixels each side, and a radius of 12 is 48, before the shrink.
  #[test]
  fn a_gap_and_a_radius_are_in_the_cards_pixels() {
    let rect = Rect::from_xy(0, 0, 800, 400);
    let look = WindowLook {
      gap: 10.0,
      corner_radius: Some(12.0),
      badge: None,
      tile: None,
      minimized: None,
    };
    let shape = Shape::new(&rect, 8.0, None, &look, 0.25);
    assert!((shape.shrink.0 - 0.9).abs() < 1e-6);
    assert!((shape.shrink.1 - 0.8).abs() < 1e-6);
    // Shown as 48 once shrunk by the least of the two.
    assert!((shape.card_radius * 0.8 - 48.0).abs() < 1e-4);
    assert!((shape.radius - 8.0).abs() < f32::EPSILON);
  }

  #[test]
  fn a_huge_gap_leaves_a_sliver_of_its_window() {
    let rect = Rect::from_xy(0, 0, 100, 100);
    let look = WindowLook {
      gap: 100.0,
      ..WindowLook::default()
    };
    let shape = Shape::new(&rect, 0.0, None, &look, 1.0);
    assert_eq!(shape.shrink, (0.1, 0.1));
  }
}
