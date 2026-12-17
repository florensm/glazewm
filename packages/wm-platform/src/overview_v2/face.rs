//! What a card shows, in its own pixels: its wallpaper, its workspace's
//! windows, a "+" for a workspace not active yet, and the rings marking
//! what is selected, clipped to rounded corners.
//!
//! A flat card has one face. A bent card has one per strip, each cut to
//! its slice and turned a little more than the last; they share every
//! brush and property, so the copies cost only their visuals.

use windows::{
  core::ComInterface,
  Foundation::Numerics::Vector3,
  UI::Composition::{
    CompositionBorderMode, CompositionRoundedRectangleGeometry,
    CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
  },
};

use super::{
  math::Matrix,
  motion::{size, CardProps},
  ring::{Ring, RingPlace},
};
use crate::{
  platform_impl::{
    composition::with_composition_thread, turned_visual::to_matrix4x4,
  },
  Color,
};

pub(super) struct Face {
  /// Clipped to the card's rounded corners.
  root: ContainerVisual,
  clip: CompositionRoundedRectangleGeometry,
  wallpaper: SpriteVisual,

  /// Holds the windows, mapped onto the card by its workspace's fit.
  content: ContainerVisual,
  plus: SpriteVisual,

  /// Around the card while selected, and around its window under the
  /// cursor.
  ring: Ring,
  window_ring: Ring,
}

impl Face {
  /// A face showing `wallpaper`, its corners rounded as `props` has them,
  /// added on top of `parent`.
  pub fn create(
    parent: &ContainerVisual,
    wallpaper: &CompositionSurfaceBrush,
    props: &CardProps,
  ) -> crate::Result<Self> {
    let (brush, props) = (wallpaper.clone(), props.clone());
    let (root, clip, wallpaper, content, plus) =
      with_composition_thread(move |compositor, _| {
        let root = compositor.CreateContainerVisual()?;
        // Its rounded edges stay smooth inside a strip's hard ones.
        root.SetBorderMode(CompositionBorderMode::Soft)?;
        let clip = compositor.CreateRoundedRectangleGeometry()?;
        root
          .SetClip(&compositor.CreateGeometricClipWithGeometry(&clip)?)?;
        props.bind_corner(&compositor, &clip.cast()?)?;

        let wallpaper = compositor.CreateSpriteVisual()?;
        wallpaper.SetBrush(&brush)?;
        let content = compositor.CreateContainerVisual()?;
        let plus = compositor.CreateSpriteVisual()?;
        plus.SetIsVisible(false)?;
        let children = root.Children()?;
        children.InsertAtTop(&wallpaper)?;
        children.InsertAtTop(&content)?;
        children.InsertAtTop(&plus)?;
        Ok((root, clip, wallpaper, content, plus))
      })?;

    parent.Children()?.InsertAtTop(&root)?;
    let ring = Ring::create(&root)?;
    let window_ring = Ring::create(&content)?;
    Ok(Self {
      root,
      clip,
      wallpaper,
      content,
      plus,
      ring,
      window_ring,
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

  /// Sizes it to a card of `width` and `height`, its windows mapped on by
  /// `fit`.
  pub fn size(
    &self,
    (width, height): (f32, f32),
    fit: &Matrix,
  ) -> crate::Result<()> {
    self.root.SetSize(size(width, height))?;
    self.clip.SetSize(size(width, height))?;
    self.wallpaper.SetSize(size(width, height))?;
    self.content.SetTransformMatrix(to_matrix4x4(fit))?;
    Ok(())
  }

  /// Draws the window ring over windows just added.
  pub fn raise_window_ring(&self) -> crate::Result<()> {
    self.window_ring.raise()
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

  /// Rings the card at `card` and a window at `window`, in `color`; each
  /// hidden for `None`.
  pub fn mark(
    &self,
    card: Option<&RingPlace>,
    window: Option<&RingPlace>,
    color: Color,
  ) -> crate::Result<()> {
    self.ring.show(card, color)?;
    self.window_ring.show(window, color)
  }
}
