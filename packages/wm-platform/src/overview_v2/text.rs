//! Text the overview draws: workspace names and the like, as pictures on
//! composition surfaces.

use crate::{
  platform_impl::overview_visuals::Painting,
  surface::Surface,
  text::{draw_text, text_width, Align, Fonts},
  Color, Rect,
};

/// A line of text drawn into a composition surface, redrawn only when
/// what it shows changes.
pub(super) struct TextPicture {
  painting: Painting,
  drawn: Option<(String, f32, Color)>,
}

impl TextPicture {
  pub fn new() -> crate::Result<Self> {
    Ok(Self {
      painting: Painting::create()?,
      drawn: None,
    })
  }

  /// Draws `text` `size` pixels high in `color`, unless it shows that
  /// already. Returns its size in pixels.
  pub fn draw(
    &mut self,
    fonts: &mut Fonts,
    text: &str,
    size: f32,
    color: Color,
  ) -> (i32, i32) {
    let wanted = (text.to_string(), size, color);
    if self.drawn.as_ref() == Some(&wanted) {
      return self.painting.size();
    }

    let font = fonts.get(size, true);
    // Room for descenders and the font's own line spacing.
    #[allow(clippy::cast_possible_truncation)]
    let height = (size * 1.5).ceil() as i32;
    let width = text_width(&font, text).max(1) + 4;

    let Some(mut surface) = Surface::new(width, height) else {
      return self.painting.size();
    };
    draw_text(
      &mut surface,
      &font,
      text,
      &Rect::from_xy(0, 0, width, height),
      color,
      Align::Center,
    );

    let pixels = surface.pixels().to_vec();
    match self.painting.draw(width, height, pixels) {
      Ok(()) => self.drawn = Some(wanted),
      Err(err) => tracing::warn!("Failed to draw overview text: {err}"),
    }
    self.painting.size()
  }

  pub fn painting(&self) -> &Painting {
    &self.painting
  }
}
