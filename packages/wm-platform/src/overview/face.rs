//! What a card shows, in its own pixels: its wallpaper, its workspace's
//! windows, a "+" for a workspace not active yet, a shade dimming it
//! while another card is selected, and its outline while selected,
//! clipped to rounded corners.
//!
//! A flat card has one face. A bent card has one per strip, each cut to
//! its slice and turned a little more than the last; they share every
//! brush and property, so the copies cost only their visuals.

use windows::{
  core::ComInterface,
  Foundation::Numerics::{Vector2, Vector3},
  UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry,
    CompositionSurfaceBrush, Compositor, ContainerVisual, ShapeVisual,
    SpriteVisual,
  },
};

use super::motion::{size, CardProps};
use crate::{platform_impl::composition::to_ui_color, Color};

/// What dims a card while another is selected.
const SHADE: Color = Color {
  r: 0,
  g: 0,
  b: 0,
  a: 255,
};

pub(super) struct Face {
  /// Clipped to the card's rounded corners.
  root: ContainerVisual,
  clip: CompositionRoundedRectangleGeometry,
  wallpaper: SpriteVisual,

  /// Holds the windows, mapped onto the card as `CardProps::set_fit`
  /// says.
  content: ContainerVisual,
  plus: SpriteVisual,
  outline: ShapeVisual,
}

impl Face {
  /// A face showing `wallpaper`, its corners rounded as `props` has them,
  /// its outline in `outline_brush`, added on top of `parent`. Must run on
  /// the composition thread.
  pub fn create(
    compositor: &Compositor,
    parent: &ContainerVisual,
    wallpaper: &CompositionSurfaceBrush,
    outline_brush: &CompositionColorBrush,
    props: &CardProps,
  ) -> windows::core::Result<Self> {
    let root = compositor.CreateContainerVisual()?;
    let clip = compositor.CreateRoundedRectangleGeometry()?;
    root.SetClip(&compositor.CreateGeometricClipWithGeometry(&clip)?)?;
    props.bind_corner(compositor, &clip.cast()?)?;

    let wallpaper_sprite = compositor.CreateSpriteVisual()?;
    wallpaper_sprite.SetBrush(wallpaper)?;
    let content = compositor.CreateContainerVisual()?;
    props.bind_content(compositor, &content.cast()?)?;
    let plus = compositor.CreateSpriteVisual()?;
    plus.SetIsVisible(false)?;
    let shade = compositor.CreateSpriteVisual()?;
    shade.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
    shade.SetBrush(
      &compositor.CreateColorBrushWithColor(to_ui_color(SHADE))?,
    )?;
    props.bind_shade(compositor, &shade.cast()?)?;

    let geometry = compositor.CreateRoundedRectangleGeometry()?;
    let stroke = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
    stroke.SetStrokeBrush(outline_brush)?;
    let outline = compositor.CreateShapeVisual()?;
    outline.Shapes()?.Append(&stroke)?;
    props.bind_outline(
      compositor,
      &outline.cast()?,
      &stroke.cast()?,
      &geometry.cast()?,
    )?;

    let children = root.Children()?;
    children.InsertAtTop(&wallpaper_sprite)?;
    children.InsertAtTop(&content)?;
    children.InsertAtTop(&plus)?;
    children.InsertAtTop(&shade)?;
    children.InsertAtTop(&outline)?;

    parent.Children()?.InsertAtTop(&root)?;
    let wallpaper = wallpaper_sprite;
    Ok(Self {
      root,
      clip,
      wallpaper,
      content,
      plus,
      outline,
    })
  }

  /// Where the windows go.
  pub fn content(&self) -> &ContainerVisual {
    &self.content
  }

  /// Moves it `left` pixels left in its parent, as a strip's slice.
  pub fn shift(&self, left: f32) -> crate::Result<()> {
    self.root.SetOffset(Vector3 {
      X: -left,
      Y: 0.0,
      Z: 0.0,
    })?;
    Ok(())
  }

  /// Sizes it to a card of `width` and `height`.
  pub fn size(&self, (width, height): (f32, f32)) -> crate::Result<()> {
    self.root.SetSize(size(width, height))?;
    self.clip.SetSize(size(width, height))?;
    self.wallpaper.SetSize(size(width, height))?;
    self.outline.SetSize(size(width, height))?;
    Ok(())
  }

  /// Shows `plus`, its brush, size and offset, in the middle of a
  /// workspace not active yet, its wallpaper faded; or neither.
  pub fn show_plus(
    &self,
    plus: Option<(&CompositionSurfaceBrush, (f32, f32), Vector3)>,
  ) -> crate::Result<()> {
    self.plus.SetIsVisible(plus.is_some())?;
    // Faded, so an empty card reads as one to fill.
    self
      .wallpaper
      .SetOpacity(if plus.is_some() { 0.5 } else { 1.0 })?;
    if let Some((brush, (width, height), offset)) = plus {
      self.plus.SetBrush(brush)?;
      self.plus.SetSize(size(width, height))?;
      self.plus.SetOffset(offset)?;
    }
    Ok(())
  }
}
