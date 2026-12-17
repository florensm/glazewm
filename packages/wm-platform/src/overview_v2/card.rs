//! One workspace's card: its wallpaper and windows at full size, clipped
//! to rounded corners and placed by its pose, with its name under it.
//!
//! A bent card shows its face through a `CompositionVisualSurface`, cut
//! into strips each turned about the vertical alone, so the face is laid
//! out once and drawn bent without copies of its windows.

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
  time::Instant,
};

use windows::{
  core::ComInterface,
  Foundation::Numerics::{Matrix3x2, Vector3},
  Win32::Foundation::{HWND, RECT},
  UI::Composition::{
    CompositionRoundedRectangleGeometry, CompositionStretch,
    CompositionSurfaceBrush, CompositionVisualSurface, ContainerVisual,
    SpriteVisual, Visual,
  },
};

use super::{
  captures::{Feed, Feeds},
  layout::{strip_width, Area, Pose, Room, STRIPS},
  math,
  motion::{size, CardHandles, CardProps, Track},
  ring::{Ring, RingPlace},
  text::TextPicture,
  window_visual::WindowVisual,
};
use crate::{
  platform_impl::{
    composition::with_composition_thread, turned_visual::to_matrix4x4,
  },
  text::Fonts,
  Color, OverviewWorkspace, Rect,
};

/// How a screen's cards look, alike for each.
pub(super) struct CardLook {
  pub room: Room,

  /// The working area, in screen coordinates: what a card shows at full
  /// size.
  pub work: Rect,

  /// Corner radius in screen pixels.
  pub radius: f32,

  /// Height of a name, in pixels.
  pub label_size: f32,

  pub text: Color,

  /// Color of the ring around what is selected, and its width in pixels.
  pub accent: Color,
  pub ring: f32,

  /// Corner radius of a window, in pixels.
  pub window_radius: f32,
}

impl CardLook {
  /// Space between a card's bottom edge and its name, in pixels.
  pub fn label_gap(&self) -> f32 {
    (self.room.label - self.label_size * 1.5).max(0.0) / 2.0
  }
}

pub(super) struct Card {
  /// Name of the workspace it shows.
  name: String,

  /// Placed by the card's pose; holds its face, or its strips if bent.
  group: ContainerVisual,

  /// What the card shows, flat, in its own pixels.
  face: ContainerVisual,

  /// The face's clipped content, scaled by `detail` while bent.
  body: ContainerVisual,

  /// The scale a bent card's face is drawn at before it is cut into
  /// strips: about its size on screen, so it costs no more than it shows.
  detail: f32,
  clip: CompositionRoundedRectangleGeometry,

  /// Set up the first time the card bends.
  strips: Option<Strips>,

  wallpaper: SpriteVisual,
  content: ContainerVisual,
  windows: Vec<WindowVisual>,

  /// How its workspace's content maps onto it.
  fit: ContentFit,

  /// The "+" on a card of a workspace not active yet.
  plus: SpriteVisual,
  plus_text: TextPicture,

  label: SpriteVisual,
  label_text: TextPicture,

  /// Around the card while selected, and around its window under the
  /// cursor.
  ring: Ring,
  window_ring: Ring,

  props: CardProps,

  /// Where it is along its last motion.
  pub track: Track,

  /// The layers it was added to, to leave on drop.
  layers: (ContainerVisual, ContainerVisual),
}

impl Card {
  /// A card showing `wallpaper` behind its windows, added on top of
  /// `cards`, its name on top of `labels`.
  pub fn create(
    cards: &ContainerVisual,
    labels: &ContainerVisual,
    wallpaper: &CompositionSurfaceBrush,
  ) -> crate::Result<Self> {
    let wallpaper_brush = wallpaper.clone();
    let (group, face, body, clip, wallpaper, content, plus, label, props) =
      with_composition_thread(move |compositor, _| {
        let group = compositor.CreateContainerVisual()?;
        let face = compositor.CreateContainerVisual()?;
        // Clipped inside the face, not on it: a visual surface draws its
        // source's subtree, whatever the source's own clip.
        let body = compositor.CreateContainerVisual()?;
        let clip = compositor.CreateRoundedRectangleGeometry()?;
        body
          .SetClip(&compositor.CreateGeometricClipWithGeometry(&clip)?)?;

        let wallpaper = compositor.CreateSpriteVisual()?;
        wallpaper.SetBrush(&wallpaper_brush)?;
        let content = compositor.CreateContainerVisual()?;
        let plus = compositor.CreateSpriteVisual()?;
        plus.SetIsVisible(false)?;
        let children = body.Children()?;
        children.InsertAtTop(&wallpaper)?;
        children.InsertAtTop(&content)?;
        children.InsertAtTop(&plus)?;
        face.Children()?.InsertAtTop(&body)?;
        group.Children()?.InsertAtTop(&face)?;

        let label = compositor.CreateSpriteVisual()?;
        let props = CardProps::bind(
          &compositor,
          &group.cast()?,
          &clip.cast()?,
          &label.cast()?,
        )?;
        Ok((
          group, face, body, clip, wallpaper, content, plus, label, props,
        ))
      })?;

    cards.Children()?.InsertAtTop(&group)?;
    labels.Children()?.InsertAtTop(&label)?;
    let ring = Ring::create(&body)?;
    let window_ring = Ring::create(&content)?;

    Ok(Self {
      name: String::new(),
      group,
      face,
      body,
      detail: 1.0,
      clip,
      strips: None,
      wallpaper,
      content,
      windows: Vec::new(),
      fit: ContentFit::default(),
      plus,
      plus_text: TextPicture::new()?,
      label,
      label_text: TextPicture::new()?,
      ring,
      window_ring,
      props,
      track: Track::at_rest(Pose::real((0.0, 0.0))),
      layers: (cards.clone(), labels.clone()),
    })
  }

  pub fn name(&self) -> &str {
    &self.name
  }

  /// Shows `workspace` as `look` has it, bent into strips if `is_bent`.
  /// Windows it adds show by DWM thumbnails on `thumbnail_on`, if given,
  /// until their captures' first frames.
  pub fn show(
    &mut self,
    workspace: &OverviewWorkspace,
    look: &CardLook,
    is_bent: bool,
    feeds: &mut Feeds,
    fonts: &mut Fonts,
    thumbnail_on: Option<HWND>,
  ) -> crate::Result<()> {
    self.name.clone_from(&workspace.name);
    let (width, height) = look.room.card;
    self.props.set_room(&look.room)?;
    self.group.SetSize(size(width, height))?;
    self.face.SetSize(size(width, height))?;
    self.clip.SetSize(size(width, height))?;
    self.wallpaper.SetSize(size(width, height))?;
    self.set_bent(is_bent, &look.room)?;

    self.fit = ContentFit::new(&look.work, &workspace.content_rect);
    self
      .content
      .SetTransformMatrix(to_matrix4x4(&self.fit.matrix()))?;
    self.show_windows(workspace, feeds, thumbnail_on)?;
    self.show_plus(workspace.is_new, look, fonts)?;

    let (label_width, label_height) = self.label_text.draw(
      fonts,
      &workspace.label,
      look.label_size,
      look.text,
    );
    self.label.SetBrush(self.label_text.painting().brush())?;
    #[allow(clippy::cast_precision_loss)]
    self
      .label
      .SetSize(size(label_width as f32, label_height as f32))?;
    Ok(())
  }

  /// Draws it, and its name, over the other cards and theirs.
  pub fn raise(&self) -> crate::Result<()> {
    let group: Visual = self.group.cast()?;
    let label: Visual = self.label.cast()?;
    for (layer, visual) in
      [(&self.layers.0, group), (&self.layers.1, label)]
    {
      let children = layer.Children()?;
      children.Remove(&visual)?;
      children.InsertAtTop(&visual)?;
    }
    Ok(())
  }

  /// Shows its face flat, or through strips bent by its pose's `Bend`,
  /// sized for `room`.
  fn set_bent(&mut self, is_bent: bool, room: &Room) -> crate::Result<()> {
    if is_bent && self.strips.is_none() {
      self.strips = Some(Strips::create(&self.face, &self.props)?);
    }
    let Some(strips) = &self.strips else {
      return Ok(());
    };
    if is_bent {
      strips.size(room, self.detail)?;
    }
    if is_bent == strips.is_shown {
      return Ok(());
    }
    // Flat, the face shows itself, at full size.
    let scale = if is_bent { self.detail } else { 1.0 };
    self.body.SetScale(Vector3 {
      X: scale,
      Y: scale,
      Z: 1.0,
    })?;

    let children = self.group.Children()?;
    if is_bent {
      children.Remove(&self.face)?;
      children.InsertAtTop(&strips.holder)?;
    } else {
      children.Remove(&strips.holder)?;
      children.InsertAtTop(&self.face)?;
    }
    if let Some(strips) = &mut self.strips {
      strips.is_shown = is_bent;
    }
    Ok(())
  }

  /// Draws a bent card's face at `detail` times its size, from 0.05 to 1,
  /// in steps so small changes of scale don't redraw it.
  pub fn set_detail(
    &mut self,
    detail: f32,
    room: &Room,
  ) -> crate::Result<()> {
    let detail = ((detail.clamp(0.05, 1.0) * 20.0).ceil() / 20.0).min(1.0);
    if (detail - self.detail).abs() < f32::EPSILON {
      return Ok(());
    }
    self.detail = detail;
    let Some(strips) = self.strips.as_ref().filter(|s| s.is_shown) else {
      return Ok(());
    };
    self.body.SetScale(Vector3 {
      X: detail,
      Y: detail,
      Z: 1.0,
    })?;
    strips.size(room, detail)
  }

  /// Draws it and its name, or leaves both out of drawing altogether
  /// while out of sight.
  pub fn set_shown(&self, is_shown: bool) -> crate::Result<()> {
    self.group.SetIsVisible(is_shown)?;
    self.label.SetIsVisible(is_shown)?;
    Ok(())
  }

  /// What of it moves, for a `Motion`.
  pub fn handles(&self) -> crate::Result<CardHandles> {
    Ok(CardHandles {
      props: self.props.clone(),
      card: self.group.cast()?,
      label: self.label.cast()?,
    })
  }

  /// Shows the windows of `workspace` that are on screen there, keeping
  /// the visuals of those it showed already.
  fn show_windows(
    &mut self,
    workspace: &OverviewWorkspace,
    feeds: &mut Feeds,
    thumbnail_on: Option<HWND>,
  ) -> crate::Result<()> {
    let mut kept = std::mem::take(&mut self.windows)
      .into_iter()
      .map(|visual| (visual.hwnd(), visual))
      .collect::<HashMap<_, _>>();
    self.content.Children()?.RemoveAll()?;

    for window in workspace
      .windows
      .iter()
      .filter(|window| !window.is_minimized && !window.is_hidden_tab)
    {
      let mut visual = if let Some(visual) = kept.remove(&window.hwnd) {
        visual
      } else {
        let Some(feed) = feeds.get(window.hwnd) else {
          continue;
        };
        WindowVisual::create(
          window.hwnd,
          feed,
          &self.content,
          thumbnail_on,
        )?
      };
      visual.place(
        &self.fit.local(&window.rect),
        f32::from(window.opacity) / 255.0,
      )?;
      visual.attach()?;
      self.windows.push(visual);
    }
    self.window_ring.raise()
  }

  /// Rings the card if `is_selected`, and its window `window`, if it
  /// shows it, as `look` has rings at the card's `scale`.
  pub fn mark(
    &self,
    is_selected: bool,
    window: Option<isize>,
    look: &CardLook,
    scale: f32,
  ) -> crate::Result<()> {
    let scale = scale.max(0.01);
    let (width, height) = look.room.card;
    let card = RingPlace {
      rect: (0.0, 0.0, width, height),
      thickness: look.ring / scale,
      radius: look.radius / scale,
    };
    self.ring.show(is_selected.then_some(&card), look.accent)?;

    let content_scale = scale * self.fit.scale.max(0.01);
    let window = window
      .and_then(|hwnd| self.windows.iter().find(|w| w.hwnd() == hwnd))
      .map(|window| {
        let rect = window.rect();
        #[allow(clippy::cast_precision_loss)]
        RingPlace {
          rect: (
            rect.x() as f32,
            rect.y() as f32,
            rect.width() as f32,
            rect.height() as f32,
          ),
          thickness: look.ring / content_scale,
          radius: look.window_radius / content_scale,
        }
      });
    self.window_ring.show(window.as_ref(), look.accent)
  }

  /// Greys and fades its windows `matches` lacks, or brings every one
  /// back for `None`.
  pub fn set_misses(
    &self,
    matches: Option<&HashSet<isize>>,
  ) -> crate::Result<()> {
    self.windows.iter().try_for_each(|window| {
      window.set_miss(matches.is_some_and(|m| !m.contains(&window.hwnd())))
    })
  }

  /// Window `hwnd`'s rect on the card, in its own pixels (x, y, width,
  /// height), and its capture.
  #[allow(clippy::cast_precision_loss)]
  pub fn window_on_card(&self, hwnd: isize) -> Option<(Area, Rc<Feed>)> {
    let window = self.windows.iter().find(|w| w.hwnd() == hwnd)?;
    let (rect, fit) = (window.rect(), &self.fit);
    Some((
      (
        fit.offset.0 + rect.x() as f32 * fit.scale,
        fit.offset.1 + rect.y() as f32 * fit.scale,
        rect.width() as f32 * fit.scale,
        rect.height() as f32 * fit.scale,
      ),
      window.feed().clone(),
    ))
  }

  /// Shows window `hwnd` faint while dragged off it, or whole again.
  pub fn set_lifted(
    &self,
    hwnd: isize,
    is_lifted: bool,
  ) -> crate::Result<()> {
    self
      .windows
      .iter()
      .filter(|window| window.hwnd() == hwnd)
      .try_for_each(|window| window.set_lifted(is_lifted))
  }

  /// Where `point`, in the card's own pixels, is on its workspace, in the
  /// screen coordinates its windows sit at.
  #[allow(clippy::cast_possible_truncation)]
  pub fn workspace_point(&self, point: (f32, f32)) -> crate::Point {
    let fit = &self.fit;
    let scale = fit.scale.max(0.01);
    crate::Point {
      x: fit.origin.0 + ((point.0 - fit.offset.0) / scale).round() as i32,
      y: fit.origin.1 + ((point.1 - fit.offset.1) / scale).round() as i32,
    }
  }

  /// The top-most window at `point`, in the card's own pixels.
  #[allow(clippy::cast_possible_truncation)]
  pub fn window_at(&self, point: (f32, f32)) -> Option<isize> {
    let fit = &self.fit;
    if fit.scale <= 0.0 {
      return None;
    }
    let x = ((point.0 - fit.offset.0) / fit.scale).round() as i32;
    let y = ((point.1 - fit.offset.1) / fit.scale).round() as i32;
    self
      .windows
      .iter()
      .rev()
      .find(|window| window.rect().contains_point(&crate::Point { x, y }))
      .map(WindowVisual::hwnd)
  }

  /// Leans it toward the cursor, `about_x` and `about_y` degrees.
  pub fn lean_to(&self, about_x: f32, about_y: f32) -> crate::Result<()> {
    self.props.lean_to(about_x, about_y)
  }

  /// Stands it straight at once.
  pub fn unlean(&self) -> crate::Result<()> {
    self.props.unlean()
  }

  /// Moves its windows' thumbnails to where it is at `now` in `room`.
  /// Returns whether any is left.
  #[allow(clippy::cast_possible_truncation, clippy::float_cmp)]
  pub fn place_thumbnails(&mut self, now: Instant, room: &Room) -> bool {
    let pose = self.track.pose(now);
    let (width, height) = room.card;
    let fit = self.fit;
    let to_screen = move |x: f32, y: f32| {
      let on_card =
        (fit.offset.0 + x * fit.scale, fit.offset.1 + y * fit.scale);
      (
        pose.x + (on_card.0 - width / 2.0) * pose.scale,
        pose.y + (on_card.1 - height / 2.0) * pose.scale,
      )
    };
    // Thumbnails only move and scale: a turned, bent or lifted card hides
    // them.
    let is_flat = pose.rot_x == 0.0
      && pose.rot_y == 0.0
      && pose.z == 0.0
      && pose.orbit == 0.0
      && pose.bend == 0.0;

    let (half_width, half_height) =
      (width * pose.scale / 2.0, height * pose.scale / 2.0);
    // The card, on the screen: DWM draws a thumbnail past its window.
    let card = RECT {
      left: (pose.x - half_width).max(0.0).round() as i32,
      top: (pose.y - half_height).max(0.0).round() as i32,
      right: (pose.x + half_width).min(room.size.0).round() as i32,
      bottom: (pose.y + half_height).min(room.size.1).round() as i32,
    };

    let mut is_left = false;
    for window in &mut self.windows {
      is_left |= window.place_thumbnail(
        is_flat.then_some(&to_screen as &dyn Fn(f32, f32) -> (f32, f32)),
        &card,
        pose.opacity,
      );
    }
    is_left
  }

  /// Shows a "+" in the middle of a workspace not active yet.
  fn show_plus(
    &mut self,
    is_new: bool,
    look: &CardLook,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    self.plus.SetIsVisible(is_new)?;
    // Faded, so an empty card reads as one to fill.
    self.wallpaper.SetOpacity(if is_new { 0.5 } else { 1.0 })?;
    if !is_new {
      return Ok(());
    }

    let (width, height) = look.room.card;
    let (plus_width, plus_height) =
      self.plus_text.draw(fonts, "+", height * 0.3, look.text);
    self.plus.SetBrush(self.plus_text.painting().brush())?;
    #[allow(clippy::cast_precision_loss)]
    let (plus_width, plus_height) =
      (plus_width as f32, plus_height as f32);
    self.plus.SetSize(size(plus_width, plus_height))?;
    self.plus.SetOffset(Vector3 {
      X: (width - plus_width) / 2.0,
      Y: (height - plus_height) / 2.0,
      Z: 0.0,
    })?;
    Ok(())
  }
}

impl Drop for Card {
  fn drop(&mut self) {
    self.windows.clear();
    let (cards, labels) = &self.layers;
    if let Ok(children) = cards.Children() {
      let _ = children.Remove(&self.group);
    }
    if let Ok(children) = labels.Children() {
      let _ = children.Remove(&self.label);
    }
  }
}

/// A bent card's strips: sprites side by side, each painted with its
/// part of the card's face and placed on the arc by the card's `Bend`.
struct Strips {
  holder: ContainerVisual,
  surface: CompositionVisualSurface,
  sprites: Vec<(SpriteVisual, CompositionSurfaceBrush)>,

  /// Whether `holder` is on the card in place of its face.
  is_shown: bool,
}

impl Strips {
  /// Strips showing `face`, bound to the card's `props`.
  fn create(
    face: &ContainerVisual,
    props: &CardProps,
  ) -> crate::Result<Self> {
    let (face, props) = (face.clone(), props.clone());
    with_composition_thread(move |compositor, _| {
      let holder = compositor.CreateContainerVisual()?;
      let surface = compositor.CreateVisualSurface()?;
      surface.SetSourceVisual(&face)?;

      let children = holder.Children()?;
      let mut sprites = Vec::with_capacity(STRIPS);
      for index in 0..STRIPS {
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        #[allow(clippy::cast_precision_loss)]
        let k = (index as f32 + 0.5) / STRIPS as f32 - 0.5;
        props.bind_strip(&compositor, &sprite.cast()?, k)?;
        children.InsertAtTop(&sprite)?;
        sprites.push((sprite, brush));
      }
      Ok(Self {
        holder,
        surface,
        sprites,
        is_shown: false,
      })
    })
  }

  /// Sizes each strip to its part of a card in `room`, a pixel wider than
  /// its share, so turned neighbours leave no seam, its face drawn at
  /// `detail` times its size and scaled back up.
  fn size(&self, room: &Room, detail: f32) -> crate::Result<()> {
    let (width, height) = room.card;
    let strip = strip_width(room);
    self
      .surface
      .SetSourceSize(size(width * detail, height * detail))?;
    for (index, (sprite, brush)) in self.sprites.iter().enumerate() {
      #[allow(clippy::cast_precision_loss)]
      let left = index as f32 * strip;
      sprite.SetSize(size((strip + 1.0).min(width - left), height))?;
      brush.SetTransformMatrix(Matrix3x2 {
        M11: 1.0 / detail,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0 / detail,
        M31: -left,
        M32: 0.0,
      })?;
    }
    Ok(())
  }
}

/// How a workspace's content maps onto its card: the content area (wider
/// than the working area for a scrolling workspace's strip) shrunk to fit
/// the card and centered on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ContentFit {
  /// Top-left of the content, in screen coordinates.
  origin: (i32, i32),
  scale: f32,
  /// Where the content's top-left lands on the card.
  offset: (f32, f32),
}

impl ContentFit {
  #[allow(clippy::cast_precision_loss)]
  fn new(work: &Rect, content: &Rect) -> Self {
    let content = content.union(work);
    let (card_width, card_height) =
      (work.width() as f32, work.height() as f32);
    let (content_width, content_height) = (
      content.width().max(1) as f32,
      content.height().max(1) as f32,
    );
    let scale = (card_width / content_width)
      .min(card_height / content_height)
      .min(1.0);

    Self {
      origin: (content.x(), content.y()),
      scale,
      offset: (
        (card_width - content_width * scale) / 2.0,
        (card_height - content_height * scale) / 2.0,
      ),
    }
  }

  /// `rect`, in screen coordinates, in the content's own pixels.
  fn local(&self, rect: &Rect) -> Rect {
    Rect::from_xy(
      rect.x() - self.origin.0,
      rect.y() - self.origin.1,
      rect.width(),
      rect.height(),
    )
  }

  /// The content's transform onto the card.
  fn matrix(&self) -> math::Matrix {
    math::mul(
      &math::scale(self.scale, self.scale, 1.0),
      &math::translate(self.offset.0, self.offset.1, 0.0),
    )
  }
}

#[cfg(test)]
mod tests {
  use super::ContentFit;
  use crate::Rect;

  #[test]
  fn a_workspace_on_its_area_fits_as_it_is() {
    let work = Rect::from_xy(0, 48, 2560, 1392);
    let fit = ContentFit::new(&work, &work);
    assert!((fit.scale - 1.0).abs() < f32::EPSILON);
    assert_eq!(fit.offset, (0.0, 0.0));
    assert_eq!(
      fit.local(&Rect::from_xy(10, 58, 100, 100)),
      Rect::from_xy(10, 10, 100, 100)
    );
  }

  #[test]
  fn a_wide_strip_shrinks_to_fit_and_centers() {
    let work = Rect::from_xy(0, 0, 2000, 1000);
    let strip = Rect::from_xy(-1000, 0, 4000, 1000);
    let fit = ContentFit::new(&work, &strip);
    assert!((fit.scale - 0.5).abs() < f32::EPSILON);
    assert_eq!(fit.offset, (0.0, 250.0));
    assert_eq!(fit.origin, (-1000, 0));
  }
}
