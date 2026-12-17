//! A ring around a card or window, marking what is selected.

use windows::{
  Foundation::Numerics::Vector2,
  UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry,
    CompositionSpriteShape, ContainerVisual, ShapeVisual,
  },
};

use super::motion::size;
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  Color,
};

/// Where a ring goes, in its parent's pixels: inside `rect` (x, y, width,
/// height), `thickness` wide, its outer corners rounded by `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RingPlace {
  pub rect: (f32, f32, f32, f32),
  pub thickness: f32,
  pub radius: f32,
}

pub(super) struct Ring {
  visual: ShapeVisual,
  shape: CompositionSpriteShape,
  geometry: CompositionRoundedRectangleGeometry,
  brush: CompositionColorBrush,
  parent: ContainerVisual,
}

impl Ring {
  /// A hidden ring on top of `parent`'s visuals.
  pub fn create(parent: &ContainerVisual) -> crate::Result<Self> {
    let (visual, shape, geometry, brush) =
      with_composition_thread(move |compositor, _| {
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        let brush = compositor.CreateColorBrush()?;
        let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
        shape.SetStrokeBrush(&brush)?;
        let visual = compositor.CreateShapeVisual()?;
        visual.Shapes()?.Append(&shape)?;
        visual.SetIsVisible(false)?;
        Ok((visual, shape, geometry, brush))
      })?;
    parent.Children()?.InsertAtTop(&visual)?;

    Ok(Self {
      visual,
      shape,
      geometry,
      brush,
      parent: parent.clone(),
    })
  }

  /// Shows it at `place` in `color`, or hides it for `None`.
  pub fn show(
    &self,
    place: Option<&RingPlace>,
    color: Color,
  ) -> crate::Result<()> {
    let Some(place) = place else {
      self.visual.SetIsVisible(false)?;
      return Ok(());
    };

    let (x, y, width, height) = place.rect;
    let half = place.thickness / 2.0;
    self.visual.SetSize(size(x + width, y + height))?;
    self.brush.SetColor(to_ui_color(color))?;
    self.shape.SetStrokeThickness(place.thickness)?;
    // The stroke straddles its geometry: inset by half of it, the ring
    // stays inside `rect`.
    self.geometry.SetOffset(Vector2 {
      X: x + half,
      Y: y + half,
    })?;
    self.geometry.SetSize(size(
      (width - place.thickness).max(0.0),
      (height - place.thickness).max(0.0),
    ))?;
    let radius = (place.radius - half).max(0.0);
    self.geometry.SetCornerRadius(size(radius, radius))?;
    self.visual.SetIsVisible(true)?;
    Ok(())
  }

  /// Draws it over the rest of its parent's visuals.
  pub fn raise(&self) -> crate::Result<()> {
    let children = self.parent.Children()?;
    // Not there if its parent's visuals were all removed.
    let _ = children.Remove(&self.visual);
    children.InsertAtTop(&self.visual)?;
    Ok(())
  }
}

impl Drop for Ring {
  fn drop(&mut self) {
    if let Ok(children) = self.parent.Children() {
      let _ = children.Remove(&self.visual);
    }
  }
}
