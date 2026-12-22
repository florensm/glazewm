//! The search box: what is typed, and how many windows it matches, on
//! the screen with the keyboard.

use std::time::Duration;

use windows::{
  core::h,
  Foundation::Numerics::{Vector2, Vector3},
  UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry,
    ContainerVisual, ShapeVisual, SpriteVisual,
  },
};

use super::{motion::size, search::Found, text::TextPicture};
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  text::Fonts,
  Color,
};

/// How long the box shakes as a query finds nothing, and where it is as
/// parts of that time go by, as parts of its text's height.
const SHAKE_TIME: Duration = Duration::from_millis(320);
const SHAKE: [(f32, f32); 5] = [
  (0.15, -0.6),
  (0.35, 0.45),
  (0.55, -0.3),
  (0.75, 0.15),
  (1.0, 0.0),
];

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

  /// Its text while the query finds nothing.
  pub no_match: Color,

  /// Whether it shakes then.
  pub shakes: bool,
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

  /// The query it shows, to shake only as that changes.
  shown: Option<String>,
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
      shown: None,
    })
  }

  pub fn hide(&mut self) -> crate::Result<()> {
    self.shown = None;
    self.group.SetIsVisible(false)?;
    Ok(())
  }

  /// Shows a query and what it found, if it looks for anything, or hides
  /// the box for `None`.
  #[allow(clippy::cast_precision_loss)]
  pub fn show(
    &mut self,
    search: Option<(&str, Option<&Found>)>,
    look: &SearchLook,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let Some((query, found)) = search else {
      return self.hide();
    };
    let is_nothing = found == Some(&Found::Nothing);
    let (text, subtext) = if is_nothing {
      (look.no_match, look.no_match)
    } else {
      (look.text, look.subtext)
    };

    let (query_width, text_height) =
      self.query_text.draw(fonts, query, look.text_size, text);
    let count = found.map_or_else(String::new, Found::to_string);
    let (count_width, count_height) =
      self
        .count_text
        .draw(fonts, &count, look.text_size * 0.8, subtext);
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

    self.group.StopAnimation(h!("Offset.X"))?;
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

    let is_new = self.shown.as_deref() != Some(query);
    if is_new {
      self.shown = Some(query.to_string());
    }
    if is_new && is_nothing && look.shakes {
      self.shake(left, look.text_size)?;
    }
    Ok(())
  }

  /// Shakes it from side to side about `left`, coming to rest there.
  fn shake(&self, left: f32, text_size: f32) -> crate::Result<()> {
    let group = self.group.clone();
    with_composition_thread(move |compositor, _| {
      let shake = compositor.CreateScalarKeyFrameAnimation()?;
      for (at, by) in SHAKE {
        shake.InsertKeyFrame(at, left + by * text_size)?;
      }
      shake.SetDuration(SHAKE_TIME.into())?;
      group.StartAnimation(h!("Offset.X"), &shake)
    })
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
