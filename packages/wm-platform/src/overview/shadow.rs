//! A card's shadow: a rounded sprite under its faces, the color of the
//! shadow, casting a blurred `DropShadow` of the same shape.
//!
//! The shape comes from a small rounded square stretched as a nine-grid,
//! its corners scaled to the card's on screen, so one tiny picture
//! serves every size and radius. The sprite draws the shape itself too,
//! at the shadow's opacity: a shadow is only cast by content, and drawn
//! so, under the card, it matches what it casts.

use windows::{
  core::ComInterface,
  UI::Composition::{
    CompositionColorBrush, ContainerVisual, DropShadow, SpriteVisual,
  },
};

use super::motion::{size, CardProps};
use crate::{
  paint::Canvas,
  platform_impl::{
    composition::{to_ui_color, with_composition_thread},
    painting::Painting,
  },
  Color, OverviewShadow, Rect,
};

/// Corner radius of the mask's rounded square, in its pixels.
const MASK_RADIUS: i32 = 32;

/// How a screen's cards cast their shadows, in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShadowLook {
  pub opacity: f32,
  pub blur: f32,
  pub offset: (f32, f32),
  pub color: Color,
}

impl ShadowLook {
  /// `shadow` on a monitor of `scale_factor`; `None` for no shadow.
  pub fn new(shadow: &OverviewShadow, scale_factor: f32) -> Option<Self> {
    let opacity = shadow.clamped_opacity();
    let (x, y) = shadow.clamped_offset();
    (opacity > 0.0).then(|| Self {
      opacity,
      blur: shadow.clamped_blur() * scale_factor,
      offset: (x * scale_factor, y * scale_factor),
      color: shadow.color,
    })
  }
}

pub(super) struct CardShadow {
  sprite: SpriteVisual,
  shadow: DropShadow,
  fill: CompositionColorBrush,

  /// The rounded square its shape is stretched from.
  _mask: Painting,
}

impl CardShadow {
  /// A hidden shadow of the card of `props`, not yet added anywhere.
  pub fn create(props: &CardProps) -> crate::Result<Self> {
    let mut mask = Painting::create()?;
    let side = MASK_RADIUS * 2 + 2;
    #[allow(clippy::cast_sign_loss)]
    let mut pixels = vec![0u32; (side * side) as usize];
    Canvas {
      pixels: &mut pixels,
      width: side,
      height: side,
    }
    .fill_rounded_rect(
      &Rect::from_xy(0, 0, side, side),
      MASK_RADIUS,
      Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
      },
    );
    mask.draw(side, side, pixels)?;

    let (props, source) = (props.clone(), mask.brush().clone());
    let (sprite, shadow, fill) =
      with_composition_thread(move |compositor, _| {
        #[allow(clippy::cast_precision_loss)]
        let inset = MASK_RADIUS as f32;
        let shape = compositor.CreateNineGridBrush()?;
        shape.SetSource(&source)?;
        shape.SetInsets(inset)?;
        let fill = compositor.CreateColorBrush()?;
        let painted = compositor.CreateMaskBrush()?;
        painted.SetSource(&fill)?;
        painted.SetMask(&shape)?;

        let shadow = compositor.CreateDropShadow()?;
        shadow.SetMask(&shape)?;
        props.bind_shadow(
          &compositor,
          &shadow.cast()?,
          &shape.cast()?,
          inset,
        )?;

        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&painted)?;
        sprite.SetShadow(&shadow)?;
        sprite.SetIsVisible(false)?;
        Ok((sprite, shadow, fill))
      })?;

    Ok(Self {
      sprite,
      shadow,
      fill,
      _mask: mask,
    })
  }

  /// Puts it under everything else on `group`.
  pub fn attach(&self, group: &ContainerVisual) -> crate::Result<()> {
    group.Children()?.InsertAtBottom(&self.sprite)?;
    Ok(())
  }

  /// Casts it as `look` has it under a card of `card_size`, its own
  /// pixels, or hides it for `None`.
  pub fn show(
    &self,
    look: Option<&ShadowLook>,
    props: &CardProps,
    card_size: (f32, f32),
  ) -> crate::Result<()> {
    self.sprite.SetIsVisible(look.is_some())?;
    let Some(look) = look else {
      return Ok(());
    };
    self.sprite.SetSize(size(card_size.0, card_size.1))?;
    let color = Color {
      a: 255,
      ..look.color
    };
    self.shadow.SetColor(to_ui_color(color))?;
    self.shadow.SetOpacity(look.opacity)?;
    // Drawn as faint as the shadow, so a card fading in doesn't show it
    // any darker.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let alpha = (look.opacity * 255.0).round() as u8;
    self
      .fill
      .SetColor(to_ui_color(Color { a: alpha, ..color }))?;
    props.set_shadow(look.blur, look.offset)?;
    Ok(())
  }
}
