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
  layout::Area,
  motion::{size, CardProps, Spring, SpringFeel, PER_SCALE},
  style::{OverviewExposeKeys, OverviewExposeMotion, OverviewExposeStyle},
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

/// How an exposé's changes glide: `Spread`, and places by the default
/// motion.
const SPREAD_SPRING: SpringFeel = SpringFeel {
  damping: 1.0,
  period: std::time::Duration::from_millis(55),
};

/// Smallest move of a spread window, in pixels, worth springing for.
const SPREAD_STEP: f32 = 0.25;

/// How far a window is where its exposé puts it: `Spread` on its card,
/// not at all on the desktop.
const SPREAD: &str = "(s.Spread * (1 - p.Real))";

/// How far a window a search misses is let go: whole on its card, and not
/// at all on the desktop, so it comes back as its card zooms there. One
/// not on the desktop (`Off`) stays gone.
const MISSED: &str = "(s.Miss * (1 - p.Real * (1 - s.Off)))";

/// How opaque a window is: `Alpha`, faint while dragged, fading as a
/// miss, and for a stack's hidden tab, only as far as it is spread.
const SHOWN: &str = "(s.Alpha * s.Lift \
  * (1 - s.Miss * (1 - p.Real * (1 - s.Off)) * s.MissFade) \
  * (1 - s.Off * p.Real) \
  * (1 - s.Tab * (1 - s.Spread * (1 - p.Real))))";

/// A window's scale along `axis`, `X` or `Y`: `Shrink` on its card, or its
/// spread size, `Grow` larger or shrunk as a miss; whole on the desktop.
fn scale_along(axis: char) -> String {
  let side = if axis == 'X' { 'W' } else { 'H' };
  let on_card = format!(
    "(s.Shrink.{axis} \
      + (s.Spread{side} / s.Extent.{axis} - s.Shrink.{axis}) * s.Spread)"
  );
  format!(
    "(({on_card} + (1 - {on_card}) * p.Real) \
      * (1 + s.Grow * {SPREAD}) \
      * (1 - s.Miss * s.MissShrink * {SPREAD}))"
  )
}

fn scale_expression() -> String {
  format!("Vector3({}, {}, 1)", scale_along('X'), scale_along('Y'))
}

/// The top-left of a visual centered on its window, which is about `Mid`,
/// or where it is spread to, about (`SpreadX`, `SpreadY`).
fn offset_expression() -> String {
  format!(
    "Vector3(\
      s.Mid.X + (s.SpreadX - s.Mid.X) * {SPREAD} - this.Target.Size.X * 0.5, \
      s.Mid.Y + (s.SpreadY - s.Mid.Y) * {SPREAD} - this.Target.Size.Y * 0.5, \
      0)"
  )
}

/// A badge's top-left: `Badge` from its window's middle, or where it is
/// spread to, `SpreadBadge` from the edge `BadgeSide` gives (-1 the top, 1
/// the bottom), which moves as the window grows there.
fn badge_offset_expression() -> String {
  format!(
    "Vector3(\
      s.Mid.X + (s.SpreadX - s.Mid.X) * {SPREAD} \
        + s.Badge.X + (s.SpreadBadge.X - s.Badge.X) * s.Spread, \
      s.Mid.Y + (s.SpreadY - s.Mid.Y) * {SPREAD} \
        + s.Badge.Y + (s.SpreadBadge.Y + s.BadgeSide * s.SpreadH * 0.5 \
          - s.Badge.Y) * s.Spread, \
      0)"
  )
}

/// A corner radius of a window: `Card{name}` on its card, `Spread{name}`
/// spread on it, and `{name}` on the desktop.
fn corner_radius(name: &str) -> String {
  let on_card =
    format!("(s.Card{name} + (s.Spread{name} - s.Card{name}) * s.Spread)");
  format!("(s.{name} + ({on_card} - s.{name}) * (1 - p.Real))")
}

fn corner_expression(name: &str) -> String {
  format!("Vector2(1, 1) * {}", corner_radius(name))
}

/// How thick a hit's ring is, before its window's scale: `HitWidth` as
/// wide on screen whatever that and its card's are.
fn ring_width() -> String {
  format!(
    "(s.HitWidth * {PER_SCALE} / Max({}, 0.01))",
    scale_along('X')
  )
}

/// Its middle line's top-left, size and corners, just inside its window's
/// edge.
fn ring_line() -> [(&'static str, String); 3] {
  let width = ring_width();
  [
    ("Offset", format!("Vector2({width} / 2, {width} / 2)")),
    (
      "Size",
      format!(
        "Vector2(Max(s.Extent.X - {width}, 0), \
          Max(s.Extent.Y - {width}, 0))"
      ),
    ),
    (
      "CornerRadius",
      format!(
        "Vector2(1, 1) * Max({} - {width} / 2, 0)",
        corner_radius("Radius")
      ),
    ),
  ]
}

/// The opacity of a tile or a badge: as its window's, and gone on the
/// desktop, where the window shows as it is.
fn card_only_opacity() -> String {
  format!("{SHOWN} * (1 - p.Real)")
}

/// The grey over a miss.
fn veil_opacity() -> String {
  format!("{MISSED} * s.MissVeil")
}

fn ring_opacity() -> String {
  format!("s.Hit * {}", card_only_opacity())
}

/// A window's scalar properties and where they start. Those of its
/// springs are added by them.
const SCALARS: [(&str, f32); 16] = [
  ("Off", 0.0),
  ("HitWidth", 0.0),
  ("BadgeSide", 0.0),
  ("Alpha", 1.0),
  ("Lift", 1.0),
  ("Stand", 0.0),
  ("Tab", 0.0),
  ("MissFade", 0.0),
  ("MissVeil", 0.0),
  ("MissShrink", 0.0),
  ("Radius", 0.0),
  ("CardRadius", 0.0),
  ("SpreadRadius", 0.0),
  ("BorderRadius", 0.0),
  ("CardBorderRadius", 0.0),
  ("SpreadBorderRadius", 0.0),
];

/// Its vector properties, and where both their parts start.
const VECTORS: [(&str, f32); 5] = [
  ("Shrink", 1.0),
  ("Mid", 0.0),
  ("Extent", 1.0),
  ("Badge", 0.0),
  ("SpreadBadge", 0.0),
];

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

  /// How they spread out; `None` if they don't.
  pub expose: Option<ExposeLook>,

  /// The ring round a search's hits: its width and color; `None` for
  /// none.
  pub hit: Option<(f32, Color)>,
}

/// How an exposé looks, as `OverviewExpose` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ExposeLook {
  pub style: OverviewExposeStyle,

  /// Space between windows, in the card's own pixels.
  pub gap: f32,

  /// The part of the card they take at most.
  pub max_size: f32,
  pub small_window_boost: f32,

  /// Whether stacks' hidden tabs show too.
  pub shows_tabs: bool,

  /// How much the selected window grows.
  pub lift: f32,
  pub arrow_keys: OverviewExposeKeys,
  pub motion: OverviewExposeMotion,

  /// Whether a search spreads the windows it finds anew.
  pub gathers: bool,

  /// How much a search's misses shrink.
  pub miss_shrink: f32,
}

impl ExposeLook {
  /// How windows spring to their places; `None` for at once.
  fn feel(&self) -> Option<SpringFeel> {
    let (damping, period) = match self.motion {
      OverviewExposeMotion::Smooth => return Some(SPREAD_SPRING),
      OverviewExposeMotion::Snappy => (1.0, 28),
      OverviewExposeMotion::Bouncy => (0.6, 55),
      OverviewExposeMotion::None => return None,
    };
    Some(SpringFeel {
      damping,
      period: std::time::Duration::from_millis(period),
    })
  }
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
// Each flag is a state of its own, any of which a window can be in at
// once.
#[allow(clippy::struct_excessive_bools)]
pub(super) struct WindowVisual {
  hwnd: isize,

  /// Its copy on each face.
  copies: Vec<WindowCopy>,

  /// Its place, look and opacity, which every copy's expressions read.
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

  /// Where its exposé puts it, in its card's content's pixels, once it
  /// had a place there.
  spread: Option<Area>,

  /// Its spread middle and size, which spring to `spread`.
  place: [Spring; 4],

  /// Whether it is spread, once it is known, and the spring from 0 to 1
  /// as it spreads.
  is_exposed: Option<bool>,
  exposing: Spring,

  /// Springs to `ExposeLook::lift` while selected.
  grow: Spring,

  /// Whether it is a stack's hidden tab, which shows only while spread.
  is_tab: bool,

  /// How far its ring shows, as a search finds it, and the ring's color.
  hit: Spring,
  hit_brush: CompositionColorBrush,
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

  /// The ring it shows as a search's hit.
  ring: ShapeVisual,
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
  hit: CompositionColorBrush,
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
    let (props, miss, hit, place, exposing, grow, brushes) =
      with_composition_thread(move |compositor, _| {
        let props = compositor.CreatePropertySet()?;
        for (name, value) in SCALARS {
          props.InsertScalar(&HSTRING::from(name), value)?;
        }
        for (name, value) in VECTORS {
          props.InsertVector2(
            &HSTRING::from(name),
            Vector2 { X: value, Y: value },
          )?;
        }
        let spring = |name: &str, feel: SpringFeel, step: f32| {
          Spring::bind(&compositor, &props, name, feel, step)
        };
        let miss = spring("Miss", MISS_SPRING, 0.01)?;
        let place = [
          spring("SpreadX", SPREAD_SPRING, SPREAD_STEP)?,
          spring("SpreadY", SPREAD_SPRING, SPREAD_STEP)?,
          spring("SpreadW", SPREAD_SPRING, SPREAD_STEP)?,
          spring("SpreadH", SPREAD_SPRING, SPREAD_STEP)?,
        ];
        let exposing = spring("Spread", SPREAD_SPRING, 0.01)?;
        let grow = spring("Grow", MISS_SPRING, 0.001)?;
        let hit = spring("Hit", MISS_SPRING, 0.01)?;
        let brushes = (
          compositor.CreateColorBrush()?,
          compositor.CreateColorBrush()?,
        );
        Ok((props, miss, hit, place, exposing, grow, brushes))
      })?;
    let (border_brush, hit_brush) = brushes;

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
      spread: None,
      place,
      is_exposed: None,
      exposing,
      grow,
      is_tab: false,
      hit,
      hit_brush,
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
      hit: self.hit_brush.clone(),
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
      if let Some(expose) = &look.expose {
        let feel = expose.feel().unwrap_or(SPREAD_SPRING);
        for spring in &self.place {
          spring.set_feel(feel)?;
        }
        self
          .props
          .InsertScalar(h!("MissShrink"), expose.miss_shrink)?;
      }
      if let Some((width, color)) = look.hit {
        self
          .props
          .InsertScalar(h!("HitWidth"), width / self.fit_scale)?;
        self.hit_brush.SetColor(to_ui_color(color))?;
      }
      self.redraw()?;
      self.grow()?;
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
    self.grow()?;
    self.redraw()
  }

  /// Grows it if selected, as far as its exposé has it.
  fn grow(&self) -> crate::Result<()> {
    let lift = self.look.expose.as_ref().map_or(0.0, |look| look.lift);
    self.grow.aim(if self.is_selected { lift } else { 0.0 })
  }

  /// Takes it as a window the desktop doesn't show, e.g. a minimized one,
  /// which is gone once its card is the desktop.
  pub fn set_off_desktop(&self, is_off: bool) -> crate::Result<()> {
    let off = if is_off { 1.0 } else { 0.0 };
    self.props.InsertScalar(h!("Off"), off)?;
    Ok(())
  }

  /// Takes it as a stack's hidden tab, which shows only while spread, or
  /// as a window that is on screen.
  pub fn set_tab(&mut self, is_tab: bool) -> crate::Result<()> {
    if is_tab == self.is_tab {
      return Ok(());
    }
    self.is_tab = is_tab;
    let tab = if is_tab { 1.0 } else { 0.0 };
    self.props.InsertScalar(h!("Tab"), tab)?;
    Ok(())
  }

  /// Spreads it to `area`, in its card's content's pixels: gliding there
  /// from where it was spread to, or at once the first time. Shows only
  /// while exposed.
  pub fn spread_to(&mut self, area: Area) -> crate::Result<()> {
    if self.spread == Some(area) {
      return Ok(());
    }
    let is_first = self.spread.replace(area).is_none();
    self.place_spread(is_first)?;
    self.redraw()?;
    self.place_badge()
  }

  /// Springs its spread middle and size to `spread`, less its look's gap,
  /// or puts them there `at_once`. One never spread, as a minimized window
  /// a search finds may be, stays where it sits on the desktop.
  fn place_spread(&self, at_once: bool) -> crate::Result<()> {
    let at_once = at_once || self.spread.is_none();
    let (x, y, width, height) =
      self.spread.unwrap_or_else(|| self.desktop_area());
    let is_still =
      self.look.expose.is_some_and(|look| look.feel().is_none());
    let inset = self.inset();
    let values = [
      x + width / 2.0,
      y + height / 2.0,
      inset_side(width, inset),
      inset_side(height, inset),
    ];
    for (spring, value) in self.place.iter().zip(values) {
      // Nothing glides before it first shows.
      if at_once || is_still || self.is_exposed.is_none() {
        spring.set(value)?;
      } else {
        spring.aim(value)?;
      }
    }
    Ok(())
  }

  /// Moves it to where it is spread to, or back to where it sits on the
  /// desktop; at once if it wasn't either before.
  pub fn set_exposed(&mut self, is_exposed: bool) -> crate::Result<()> {
    let was_exposed = self.is_exposed.replace(is_exposed);
    if was_exposed == Some(is_exposed) {
      return Ok(());
    }
    let value = if is_exposed { 1.0 } else { 0.0 };
    let is_still =
      self.look.expose.is_some_and(|look| look.feel().is_none());
    if was_exposed.is_none() || is_still {
      self.exposing.set(value)
    } else {
      self.exposing.aim(value)
    }
  }

  /// Where its exposé puts it, spread now or not.
  pub fn spread(&self) -> Option<Area> {
    self.spread
  }

  /// Where it shows on its card, in its content's pixels: where it is
  /// spread to while exposed, else where it sits on the desktop.
  pub fn shown_area(&self) -> Area {
    self
      .spread
      .filter(|_| self.is_exposed == Some(true))
      .unwrap_or_else(|| self.desktop_area())
  }

  #[allow(clippy::cast_precision_loss)]
  fn desktop_area(&self) -> Area {
    (
      self.rect.x() as f32,
      self.rect.y() as f32,
      self.rect.width() as f32,
      self.rect.height() as f32,
    )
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
    // A window coming back keeps how it went, so it doesn't jump.
    if is_miss {
      self.props.InsertScalar(h!("MissFade"), fade)?;
      self.props.InsertScalar(h!("MissVeil"), veil)?;
    }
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

  /// Rings it as a search's hit, if its look has hits ringed.
  pub fn set_hit(&self, is_hit: bool) -> crate::Result<()> {
    let is_ringed = is_hit && self.look.hit.is_some();
    self.hit.aim(if is_ringed { 1.0 } else { 0.0 })
  }

  /// Whether it is out of sight, so a click can't pick it: hidden by a
  /// search, or a stack's hidden tab that isn't spread.
  pub fn is_gone(&self) -> bool {
    self.is_gone || (self.is_tab && self.is_exposed != Some(true))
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
    let (width, height) = (rect.width() as f32, rect.height() as f32);
    for copy in &self.copies {
      copy.sprite.SetSize(size(width, height))?;
      copy.ring.SetSize(size(width, height))?;
    }
    self.props.InsertVector2(
      h!("Mid"),
      Vector2 {
        X: rect.x() as f32 + width / 2.0,
        Y: rect.y() as f32 + height / 2.0,
      },
    )?;
    // Divided by, so never 0.
    self.props.InsertVector2(
      h!("Extent"),
      Vector2 {
        X: width.max(1.0),
        Y: height.max(1.0),
      },
    )?;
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
    let shape_at = |on_card: (f32, f32)| {
      Shape::new(
        &self.rect,
        on_card,
        self.corner_radius,
        border.as_ref(),
        &self.look,
        self.fit_scale,
      )
    };
    let desktop = self.desktop_area();
    let spread = self.spread.unwrap_or(desktop);
    let (shape, spread) = (
      shape_at((desktop.2, desktop.3)),
      shape_at((spread.2, spread.3)),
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
      ("SpreadRadius", spread.card_radius),
      ("SpreadBorderRadius", spread.card_border_radius),
    ] {
      self.props.InsertScalar(&HSTRING::from(name), value)?;
    }

    #[allow(clippy::cast_precision_loss)]
    let (width, height) =
      (self.rect.width() as f32, self.rect.height() as f32);
    for copy in &self.copies {
      copy.corners.SetSize(size(width, height))?;
      let middle = Vector3 {
        X: width / 2.0,
        Y: height / 2.0,
        Z: 0.0,
      };
      copy.sprite.SetCenterPoint(middle)?;
      copy.ring.SetCenterPoint(middle)?;
    }
    self.place_spread(false)?;
    self.draw_border()
  }

  /// Draws its badge as its look has it, cut to fit it, or hides it.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  pub fn show_badge(&mut self, fonts: &mut Fonts) -> crate::Result<()> {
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

    // Its window's width on the card, spread or not, less a margin each
    // side.
    let least = self
      .spread
      .map_or(f32::INFINITY, |spread| spread.2)
      .min(self.rect.width() as f32);
    let width = (least - 2.0 * self.inset()) * self.fit_scale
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
    // From the middle of a window shown at `area`.
    let from_middle = |area: Area| {
      let window = (area.2 - 2.0 * inset, area.3 - 2.0 * inset);
      let (x, y) = badge_place(
        look.position,
        window,
        badge_size,
        badge_margin(look) * per,
      );
      Vector2 {
        X: x - window.0 / 2.0,
        Y: y - window.1 / 2.0,
      }
    };
    let desktop = self.desktop_area();
    self
      .props
      .InsertVector2(h!("Badge"), from_middle(desktop))?;
    let side = look.position.side();
    let spread = self.spread.unwrap_or(desktop);
    let place = from_middle(spread);
    let from_edge = place.Y - side * (spread.3 - 2.0 * inset) / 2.0;
    self.props.InsertScalar(h!("BadgeSide"), side)?;
    self.props.InsertVector2(
      h!("SpreadBadge"),
      Vector2 {
        X: place.X,
        Y: from_edge,
      },
    )?;
    for copy in &self.copies {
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
  /// `real` is its card's, which it is spread the less by.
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
    real: f32,
  ) -> bool {
    let (desktop, shown) = (self.desktop_area(), self.shown_area());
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

    let between = |from: f32, to: f32| to + (from - to) * real;
    let (x, y, width, height) = (
      between(desktop.0, shown.0),
      between(desktop.1, shown.1),
      between(desktop.2, shown.2),
      between(desktop.3, shown.3),
    );
    let placed = to_screen.zip(visible_frame(HWND(self.hwnd))).and_then(
      |(to_screen, source)| {
        let (left, top) = to_screen(x, y);
        let (right, bottom) = to_screen(x + width, y + height);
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
      children.InsertAtTop(&copy.ring)?;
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
        let _ = children.Remove(&copy.ring);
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
    hit: hit_brush,
    card,
  } = brushes;
  let fade = |visual: &windows::UI::Composition::Visual, shown: &str| {
    card.bind_window_ready(
      compositor,
      &visual.cast()?,
      "Opacity",
      &format!("{shown} * {SHOWN}"),
      props,
      ready,
    )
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
  card.bind_window(
    compositor,
    &veil.cast()?,
    "Opacity",
    &veil_opacity(),
    props,
  )?;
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
  let (scale, offset) = (scale_expression(), offset_expression());
  for visual in [sprite.cast()?, border.cast()?] {
    on_card(&visual, "Scale", &scale)?;
    on_card(&visual, "Offset", &offset)?;
  }
  if *is_tile {
    on_card(&sprite.cast()?, "Opacity", &card_only_opacity())?;
  }
  let corner = |name| corner_expression(name);
  on_card(&corners.cast()?, "CornerRadius", &corner("Radius"))?;
  on_card(&geometry.cast()?, "CornerRadius", &corner("BorderRadius"))?;

  let line = compositor.CreateRoundedRectangleGeometry()?;
  for (property, expression) in ring_line() {
    on_card(&line.cast()?, property, &expression)?;
  }
  let stroke = compositor.CreateSpriteShapeWithGeometry(&line)?;
  stroke.SetStrokeBrush(hit_brush)?;
  on_card(&stroke.cast()?, "StrokeThickness", &ring_width())?;
  let ring = compositor.CreateShapeVisual()?;
  ring.Shapes()?.Append(&stroke)?;
  on_card(&ring.cast()?, "Scale", &scale)?;
  on_card(&ring.cast()?, "Offset", &offset)?;
  on_card(&ring.cast()?, "Opacity", &ring_opacity())?;

  let badge = compositor.CreateSpriteVisual()?;
  badge.SetIsVisible(false)?;
  on_card(&badge.cast()?, "Opacity", &card_only_opacity())?;
  on_card(&badge.cast()?, "Offset", &badge_offset_expression())?;

  Ok(WindowCopy {
    sprite,
    corners,
    border,
    shape,
    geometry,
    ring,
    badge,
    parent,
  })
}

/// A side `length` long, less `inset` at each end, at least a sliver.
fn inset_side(length: f32, inset: f32) -> f32 {
  (length - 2.0 * inset).clamp(0.1 * length, length)
}

/// Space between a badge and its window's edge, in screen pixels.
fn badge_margin(look: &BadgeLook) -> f32 {
  look.size * 0.3
}

/// A window's shape on its card, spread there or not, and on the desktop,
/// in its card's content's pixels.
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
  /// Of a window at `rect`, `shown` its size on the card before its
  /// look's gap.
  fn new(
    rect: &Rect,
    shown: (f32, f32),
    corner_radius: f32,
    border: Option<&OverviewBorder>,
    look: &WindowLook,
    fit_scale: f32,
  ) -> Self {
    let (width, height) = (rect.width() as f32, rect.height() as f32);
    let per = 1.0 / fit_scale.max(0.01);
    let inset = look.gap.max(0.0) * per;
    let shrink = |side: f32, shown: f32| {
      if side > 0.0 && shown > 0.0 {
        inset_side(shown, inset) / side
      } else {
        1.0
      }
    };
    let shrink = (shrink(width, shown.0), shrink(height, shown.1));
    let least = shrink.0.min(shrink.1);
    // Its scale on the card but for the gap, which rounding ignores.
    let scale = if width > 0.0 { shown.0 / width } else { 1.0 };

    let half = (width.min(height) / 2.0).max(0.0);
    let radius = corner_radius.clamp(0.0, half);
    let on_card = look.corner_radius.map_or(radius * scale, |radius| {
      (radius.max(0.0) * per).min(half * least)
    });

    let place =
      border.map(|border| (border, BorderPlace::new(border, rect)));
    let border_radius =
      place.as_ref().map_or(0.0, |(_, place)| place.radius);
    let card_border_radius = place.map_or(0.0, |(border, place)| {
      if look.corner_radius.is_some() {
        (on_card + (border.width - place.inset) * scale).max(0.0)
      } else {
        border_radius * scale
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
  /// The border visual's size, about its window's middle: the ring's
  /// outer edge.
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
    let (width, height) = (rect.width() as f32, rect.height() as f32);
    let outset = border.width;
    let size = (width + 2.0 * outset, height + 2.0 * outset);
    // Never past the window's middle.
    let thickness = (border.width + border.overlap)
      .min(outset + width.min(height) / 2.0)
      .max(0.0);
    let inset = thickness / 2.0;

    Self {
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
  use std::collections::HashSet;

  use super::{
    badge_offset_expression, card_only_opacity, corner_expression,
    offset_expression, ring_line, ring_opacity, ring_width,
    scale_expression, veil_opacity, BorderPlace, Shape, WindowLook,
    SCALARS, VECTORS,
  };
  use crate::{Color, OverviewBorder, Rect};

  /// The properties the springs of `WindowVisual::create` add.
  const SPRUNG: [&str; 8] = [
    "Hit", "Miss", "SpreadX", "SpreadY", "SpreadW", "SpreadH", "Spread",
    "Grow",
  ];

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
      (800.0, 600.0),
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
      ..WindowLook::default()
    };
    let shape = Shape::new(&rect, (800.0, 400.0), 8.0, None, &look, 0.25);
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
    let shape = Shape::new(&rect, (100.0, 100.0), 0.0, None, &look, 1.0);
    assert_eq!(shape.shrink, (0.1, 0.1));
  }

  /// Spread at half its size, its corners shrink with it, or show as its
  /// look has them, whatever its scale.
  #[test]
  fn a_spread_window_keeps_its_looks_gap_and_corners() {
    let rect = Rect::from_xy(0, 0, 800, 400);
    let shape = |look: &WindowLook| {
      Shape::new(&rect, (400.0, 200.0), 8.0, None, look, 1.0)
    };
    let plain = shape(&WindowLook::default());
    assert_eq!(plain.shrink, (0.5, 0.5));
    assert!((plain.card_radius - 8.0).abs() < 1e-4);

    let look = shape(&WindowLook {
      gap: 10.0,
      corner_radius: Some(12.0),
      ..WindowLook::default()
    });
    assert!((look.shrink.0 * 800.0 - 380.0).abs() < 1e-3);
    assert!((look.shrink.1 * 400.0 - 180.0).abs() < 1e-3);
    let least = look.shrink.0.min(look.shrink.1);
    assert!((look.card_radius * least - 12.0).abs() < 1e-3);
  }

  /// Composition refuses an expression reading a property its set lacks,
  /// and only once it runs.
  #[test]
  fn expressions_read_only_properties_there_are() {
    let names = SCALARS
      .iter()
      .chain(&VECTORS)
      .map(|(name, _)| *name)
      .chain(SPRUNG)
      .collect::<HashSet<_>>();
    for expression in [
      scale_expression(),
      offset_expression(),
      badge_offset_expression(),
      corner_expression("Radius"),
      corner_expression("BorderRadius"),
      card_only_opacity(),
      ring_width(),
      ring_opacity(),
      veil_opacity(),
    ]
    .into_iter()
    .chain(ring_line().map(|(_, expression)| expression))
    {
      let count = |c| expression.matches(c).count();
      assert_eq!(count('('), count(')'), "{expression}");
      assert!(!expression.contains(['{', '}']), "{expression}");
      let words = expression
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .filter_map(|word| word.strip_prefix("s."));
      for word in words {
        let name = word.split('.').next().unwrap_or(word);
        assert!(names.contains(name), "{name} in {expression}");
      }
    }
  }
}
