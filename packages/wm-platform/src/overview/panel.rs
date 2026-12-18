//! A rounded panel under the cards where they rest, round them all, with
//! a line of what is selected along its top. It glides to where the
//! cards go, e.g. as a layout that follows the selection turns.

use std::time::Duration;

use windows::{
  core::HSTRING,
  Foundation::Numerics::{Vector2, Vector3},
  UI::Composition::{
    CompositionColorBrush, CompositionRoundedRectangleGeometry,
    Compositor, ContainerVisual, ImplicitAnimationCollection, ShapeVisual,
    SpriteVisual,
  },
};

use super::{layout::Area, motion::size, text::TextPicture};
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  text::Fonts,
  Color, OverviewPanel,
};

/// How long it takes to glide to a new place.
const GLIDE: Duration = Duration::from_millis(250);

/// How a screen's panel looks, in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PanelLook {
  /// Its fill; `None` draws only the header.
  pub fill: Option<Color>,
  pub padding: f32,
  pub corner_radius: f32,

  /// The header's text height, if it has one.
  pub header: Option<f32>,
  pub text: Color,
}

impl PanelLook {
  /// `panel` on a monitor of `scale_factor`, its header in `text`; `None`
  /// if it shows nothing.
  pub fn new(
    panel: &OverviewPanel,
    text: Color,
    scale_factor: f32,
  ) -> Option<Self> {
    (panel.color.is_some() || panel.header).then(|| Self {
      fill: panel.color,
      padding: panel.clamped_padding() * scale_factor,
      corner_radius: panel.clamped_corner_radius() * scale_factor,
      header: panel
        .header
        .then(|| panel.clamped_header_size() * scale_factor),
      text,
    })
  }

  /// Room the header takes above the cards, in screen pixels.
  pub fn header_room(&self) -> f32 {
    self.header.map_or(0.0, |size| size * 2.0)
  }
}

pub(super) struct Panel {
  /// Holds the rest; faded with the backdrop.
  layer: ContainerVisual,
  shape: ShapeVisual,
  geometry: CompositionRoundedRectangleGeometry,
  fill: CompositionColorBrush,

  /// Clips the header's line to the panel's width.
  header_box: ContainerVisual,
  header: SpriteVisual,
  header_text: TextPicture,

  /// Glides the panel and its header to new places.
  glides: ImplicitAnimationCollection,

  /// Where it is and how it looks, as last placed.
  placed: Option<(Area, PanelLook)>,
}

impl Panel {
  /// A hidden panel, on top of `parent`.
  pub fn create(parent: &ContainerVisual) -> crate::Result<Self> {
    let parent = parent.clone();
    let (layer, shape, geometry, fill, header_box, header, glides) =
      with_composition_thread(move |compositor, _| {
        let layer = compositor.CreateContainerVisual()?;
        layer.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        layer.SetIsVisible(false)?;

        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        let fill = compositor.CreateColorBrush()?;
        let sprite =
          compositor.CreateSpriteShapeWithGeometry(&geometry)?;
        sprite.SetFillBrush(&fill)?;
        let shape = compositor.CreateShapeVisual()?;
        shape.Shapes()?.Append(&sprite)?;
        // Its outline follows the visual as it glides.
        let follow = compositor.CreateExpressionAnimationWithExpression(
          &HSTRING::from("v.Size"),
        )?;
        follow.SetReferenceParameter(&HSTRING::from("v"), &shape)?;
        geometry.StartAnimation(&HSTRING::from("Size"), &follow)?;

        let header_box = compositor.CreateContainerVisual()?;
        header_box.SetClip(&compositor.CreateInsetClip()?)?;
        let header = compositor.CreateSpriteVisual()?;
        header_box.Children()?.InsertAtTop(&header)?;

        let children = layer.Children()?;
        children.InsertAtTop(&shape)?;
        children.InsertAtTop(&header_box)?;
        parent.Children()?.InsertAtTop(&layer)?;
        let glides = glides(&compositor)?;
        Ok((layer, shape, geometry, fill, header_box, header, glides))
      })?;

    Ok(Self {
      layer,
      shape,
      geometry,
      fill,
      header_box,
      header,
      header_text: TextPicture::new()?,
      glides,
      placed: None,
    })
  }

  /// What fades it in and out.
  pub fn layer(&self) -> &ContainerVisual {
    &self.layer
  }

  /// Puts it over `area` as `look` has it, gliding there from where it
  /// was shown, or hides it for `None`.
  pub fn place(
    &mut self,
    placed: Option<(Area, PanelLook)>,
  ) -> crate::Result<()> {
    let was_shown = self.placed.is_some();
    self.placed = placed;
    let glides = was_shown.then_some(&self.glides);
    self.shape.SetImplicitAnimations(glides)?;
    self.header_box.SetImplicitAnimations(glides)?;
    let Some(((x, y, width, height), look)) = placed else {
      self.layer.SetIsVisible(false)?;
      return Ok(());
    };
    self.layer.SetIsVisible(true)?;

    self.shape.SetIsVisible(look.fill.is_some())?;
    if let Some(fill) = look.fill {
      self.fill.SetColor(to_ui_color(fill))?;
    }
    self
      .geometry
      .SetCornerRadius(size(look.corner_radius, look.corner_radius))?;
    self.shape.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
    self.shape.SetSize(size(width, height))?;

    self.header_box.SetIsVisible(look.header.is_some())?;
    let room = look.header_room();
    let header_width = (width - 2.0 * look.padding).max(0.0);
    self.header_box.SetOffset(Vector3 {
      X: x + look.padding,
      Y: y + look.padding / 2.0,
      Z: 0.0,
    })?;
    self.header_box.SetSize(size(header_width, room))?;
    self.center_header()
  }

  /// Shows `text` in its header, if it has one; nothing for an empty one.
  pub fn set_header(
    &mut self,
    text: &str,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let Some((_, look)) = &self.placed else {
      return Ok(());
    };
    let Some(text_size) = look.header else {
      return Ok(());
    };
    self.header.SetIsVisible(!text.is_empty())?;
    if text.is_empty() {
      return Ok(());
    }
    let (width, height) =
      self.header_text.draw(fonts, text, text_size, look.text);
    self.header.SetBrush(self.header_text.painting().brush())?;
    #[allow(clippy::cast_precision_loss)]
    self.header.SetSize(size(width as f32, height as f32))?;
    self.center_header()
  }

  /// Centers the header's line in its box, or starts it at the box's left
  /// if wider.
  fn center_header(&self) -> crate::Result<()> {
    let Some(((_, _, width, _), look)) = &self.placed else {
      return Ok(());
    };
    #[allow(clippy::cast_precision_loss)]
    let (text_width, text_height) = {
      let (w, h) = self.header_text.painting().size();
      (w as f32, h as f32)
    };
    let box_width = (width - 2.0 * look.padding).max(0.0);
    self.header.SetOffset(Vector3 {
      X: ((box_width - text_width) / 2.0).max(0.0),
      Y: ((look.header_room() - text_height) / 2.0).max(0.0),
      Z: 0.0,
    })?;
    Ok(())
  }
}

/// Glides a visual's offset and size to new values set on it.
fn glides(
  compositor: &Compositor,
) -> windows::core::Result<ImplicitAnimationCollection> {
  let animations = compositor.CreateImplicitAnimationCollection()?;

  let offset = compositor.CreateVector3KeyFrameAnimation()?;
  offset.SetTarget(&HSTRING::from("Offset"))?;
  offset
    .InsertExpressionKeyFrame(1.0, &HSTRING::from("this.FinalValue"))?;
  offset.SetDuration(GLIDE.into())?;
  animations.Insert(&HSTRING::from("Offset"), &offset)?;

  let resize = compositor.CreateVector2KeyFrameAnimation()?;
  resize.SetTarget(&HSTRING::from("Size"))?;
  resize
    .InsertExpressionKeyFrame(1.0, &HSTRING::from("this.FinalValue"))?;
  resize.SetDuration(GLIDE.into())?;
  animations.Insert(&HSTRING::from("Size"), &resize)?;
  Ok(animations)
}
