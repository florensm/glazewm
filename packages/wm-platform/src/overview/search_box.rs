//! The search box: what is typed, and how many windows it matches, on
//! the screen with the keyboard.

use windows::{
  Foundation::Numerics::{Vector2, Vector3},
  UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry,
    ContainerVisual, ShapeVisual, SpriteVisual,
  },
};

use super::{motion::size, text::TextPicture};
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  text::Fonts,
  Color,
};

/// How a search box looks, in pixels.
pub(super) struct SearchLook {
  /// The screen's width, and how far below its top the box's middle is.
  pub width: f32,
  pub middle: f32,

  pub text_size: f32,

  /// Rounding of the box; `None` for round ends.
  pub corner_radius: Option<f32>,

  pub fill: Color,
  pub text: Color,
  pub subtext: Color,
}

pub(super) struct SearchBox {
  group: ContainerVisual,
  fill: ShapeVisual,
  geometry: CompositionRoundedRectangleGeometry,
  brush: CompositionColorBrush,
  query: SpriteVisual,
  query_text: TextPicture,
  count: SpriteVisual,
  count_text: TextPicture,
}

impl SearchBox {
  /// A hidden search box on top of `parent`'s visuals.
  pub fn create(parent: &ContainerVisual) -> crate::Result<Self> {
    let (group, fill, geometry, brush, query, count) =
      with_composition_thread(move |compositor, _| {
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        let brush = compositor.CreateColorBrush()?;
        let shape = compositor.CreateSpriteShapeWithGeometry(&geometry)?;
        shape.SetFillBrush(&brush)?;
        let fill = compositor.CreateShapeVisual()?;
        fill.Shapes()?.Append(&shape)?;

        let query = compositor.CreateSpriteVisual()?;
        let count = compositor.CreateSpriteVisual()?;
        let group = compositor.CreateContainerVisual()?;
        let children = group.Children()?;
        children.InsertAtTop(&fill)?;
        children.InsertAtTop(&query)?;
        children.InsertAtTop(&count)?;
        group.SetIsVisible(false)?;
        Ok((group, fill, geometry, brush, query, count))
      })?;
    parent.Children()?.InsertAtTop(&group)?;

    Ok(Self {
      group,
      fill,
      geometry,
      brush,
      query,
      query_text: TextPicture::new()?,
      count,
      count_text: TextPicture::new()?,
    })
  }

  pub fn hide(&self) -> crate::Result<()> {
    self.group.SetIsVisible(false)?;
    Ok(())
  }

  /// Shows `query` and its `matches`, or hides the box for `None`.
  #[allow(clippy::cast_precision_loss)]
  pub fn show(
    &mut self,
    search: Option<(&str, usize)>,
    look: &SearchLook,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let Some((query, matches)) = search else {
      return self.hide();
    };

    let (query_width, text_height) =
      self
        .query_text
        .draw(fonts, query, look.text_size, look.text);
    let count = match matches {
      1 => "1 window".to_string(),
      count => format!("{count} windows"),
    };
    let (count_width, count_height) = self.count_text.draw(
      fonts,
      &count,
      look.text_size * 0.8,
      look.subtext,
    );
    let (query_width, text_height) =
      (query_width as f32, text_height as f32);
    let (count_width, count_height) =
      (count_width as f32, count_height as f32);

    let pad = look.text_size;
    let gap = look.text_size;
    let height = text_height + pad;
    let width = (query_width + gap + count_width + 2.0 * pad)
      .max(look.text_size * 16.0)
      .min(look.width);
    let left = (look.width - width) / 2.0;
    let top = look.middle - height / 2.0;

    self.group.SetOffset(Vector3 {
      X: left,
      Y: top,
      Z: 0.0,
    })?;
    self.fill.SetSize(size(width, height))?;
    self.geometry.SetSize(size(width, height))?;
    let radius = look
      .corner_radius
      .map_or(height / 2.0, |radius| radius.min(height / 2.0));
    self.geometry.SetCornerRadius(Vector2 {
      X: radius,
      Y: radius,
    })?;
    self.brush.SetColor(to_ui_color(look.fill))?;

    self.query.SetBrush(self.query_text.painting().brush())?;
    self.query.SetSize(size(query_width, text_height))?;
    self.query.SetOffset(Vector3 {
      X: pad,
      Y: (height - text_height) / 2.0,
      Z: 0.0,
    })?;
    self.count.SetBrush(self.count_text.painting().brush())?;
    self.count.SetSize(size(count_width, count_height))?;
    self.count.SetOffset(Vector3 {
      X: width - pad - count_width,
      Y: (height - count_height) / 2.0,
      Z: 0.0,
    })?;
    self.group.SetIsVisible(true)?;
    Ok(())
  }
}

impl Drop for SearchBox {
  fn drop(&mut self) {
    if let Ok(parent) = self.group.Parent() {
      if let Ok(children) = parent.Children() {
        let _ = children.Remove(&self.group);
      }
    }
  }
}
