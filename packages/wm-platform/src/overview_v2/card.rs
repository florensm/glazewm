//! One workspace's card: its wallpaper and windows at full size, clipped
//! to rounded corners and placed by its pose, with its name under it.

use std::collections::HashMap;

use windows::{
  core::ComInterface,
  Foundation::Numerics::Vector3,
  UI::Composition::{
    CompositionRoundedRectangleGeometry, CompositionSurfaceBrush,
    ContainerVisual, SpriteVisual,
  },
};

use super::{
  captures::Feeds,
  layout::Room,
  math,
  motion::{size, CardHandles, CardProps},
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

  group: ContainerVisual,
  clip: CompositionRoundedRectangleGeometry,
  wallpaper: SpriteVisual,
  content: ContainerVisual,
  windows: Vec<WindowVisual>,

  /// The "+" on a card of a workspace not active yet.
  plus: SpriteVisual,
  plus_text: TextPicture,

  label: SpriteVisual,
  label_text: TextPicture,

  props: CardProps,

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
    let (group, clip, wallpaper, content, plus, label, props) =
      with_composition_thread(move |compositor, _| {
        let group = compositor.CreateContainerVisual()?;
        let clip = compositor.CreateRoundedRectangleGeometry()?;
        group
          .SetClip(&compositor.CreateGeometricClipWithGeometry(&clip)?)?;

        let wallpaper = compositor.CreateSpriteVisual()?;
        wallpaper.SetBrush(&wallpaper_brush)?;
        let content = compositor.CreateContainerVisual()?;
        let plus = compositor.CreateSpriteVisual()?;
        plus.SetIsVisible(false)?;
        let children = group.Children()?;
        children.InsertAtTop(&wallpaper)?;
        children.InsertAtTop(&content)?;
        children.InsertAtTop(&plus)?;

        let label = compositor.CreateSpriteVisual()?;
        let props = CardProps::bind(
          &compositor,
          &group.cast()?,
          &clip.cast()?,
          &label.cast()?,
        )?;
        Ok((group, clip, wallpaper, content, plus, label, props))
      })?;

    cards.Children()?.InsertAtTop(&group)?;
    labels.Children()?.InsertAtTop(&label)?;

    Ok(Self {
      name: String::new(),
      group,
      clip,
      wallpaper,
      content,
      windows: Vec::new(),
      plus,
      plus_text: TextPicture::new()?,
      label,
      label_text: TextPicture::new()?,
      props,
      layers: (cards.clone(), labels.clone()),
    })
  }

  pub fn name(&self) -> &str {
    &self.name
  }

  /// Shows `workspace` as `look` has it.
  pub fn show(
    &mut self,
    workspace: &OverviewWorkspace,
    look: &CardLook,
    feeds: &mut Feeds,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    self.name.clone_from(&workspace.name);
    let (width, height) = look.room.card;
    self.props.set_room(&look.room)?;
    self.group.SetSize(size(width, height))?;
    self.clip.SetSize(size(width, height))?;
    self.wallpaper.SetSize(size(width, height))?;

    let fit = ContentFit::new(&look.work, &workspace.content_rect);
    self
      .content
      .SetTransformMatrix(to_matrix4x4(&fit.matrix()))?;
    self.show_windows(workspace, &fit, feeds)?;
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

  /// Draws it over the other cards.
  pub fn raise(&self) -> crate::Result<()> {
    let children = self.layers.0.Children()?;
    children.Remove(&self.group)?;
    children.InsertAtTop(&self.group)?;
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
    fit: &ContentFit,
    feeds: &mut Feeds,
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
      let visual = if let Some(visual) = kept.remove(&window.hwnd) {
        visual
      } else {
        let Some(feed) = feeds.get(window.hwnd) else {
          continue;
        };
        WindowVisual::create(window.hwnd, feed, &self.content)?
      };
      visual.place(
        &fit.local(&window.rect),
        f32::from(window.opacity) / 255.0,
      )?;
      visual.attach()?;
      self.windows.push(visual);
    }
    Ok(())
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

/// How a workspace's content maps onto its card: the content area (wider
/// than the working area for a scrolling workspace's strip) shrunk to fit
/// the card and centered on it.
#[derive(Clone, Copy, Debug, PartialEq)]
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
