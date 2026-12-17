//! The `F2` settings panel on the screen with the keyboard, laid out and
//! painted as the classic overview's (`overview::settings`).

use windows::{
  Foundation::Numerics::Vector3,
  UI::Composition::{ContainerVisual, SpriteVisual},
};

use super::motion::size;
use crate::{
  overview::{
    chrome::draw_settings,
    settings::{
      SettingsFocus, SettingsLayout, SettingsPart, SETTINGS_MARGIN,
    },
  },
  platform_impl::{
    composition::with_composition_thread, overview_visuals::Painting,
  },
  surface::Surface,
  OverviewStyle,
};

/// What its footer says without a note.
const HINTS: &str =
  "\u{2191}\u{2193} select   \u{2190}\u{2192} change   \u{23ce} save   \u{232b} undo   Esc close";

pub(super) struct SettingsPanel {
  sprite: SpriteVisual,
  painting: Painting,
  parent: ContainerVisual,

  /// Where it shows: its layout and its top-left on the screen, while
  /// shown.
  shown: Option<(SettingsLayout, (f32, f32))>,
}

impl SettingsPanel {
  /// A hidden panel on top of `parent`'s visuals.
  pub fn create(parent: &ContainerVisual) -> crate::Result<Self> {
    let painting = Painting::create()?;
    let brush = painting.brush().clone();
    let sprite = with_composition_thread(move |compositor, _| {
      let sprite = compositor.CreateSpriteVisual()?;
      sprite.SetBrush(&brush)?;
      sprite.SetIsVisible(false)?;
      Ok(sprite)
    })?;
    parent.Children()?.InsertAtTop(&sprite)?;

    Ok(Self {
      sprite,
      painting,
      parent: parent.clone(),
      shown: None,
    })
  }

  /// Shows `focus`, or hides the panel for `None`, along the right of a
  /// screen of `screen_size` at `scale_factor`.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  pub fn show(
    &mut self,
    focus: Option<&SettingsFocus>,
    style: &OverviewStyle,
    scale_factor: f32,
    screen_size: (f32, f32),
  ) -> crate::Result<()> {
    let Some(focus) = focus else {
      return self.hide();
    };

    let margin = SETTINGS_MARGIN * scale_factor;
    let first = self.shown.as_ref().map_or(0, |(layout, _)| layout.first);
    let layout = SettingsLayout::new(
      &focus.settings,
      focus.selected,
      first,
      scale_factor,
      (screen_size.1 - 2.0 * margin).max(1.0) as i32,
    );
    let (width, height) = layout.size;
    let Some(mut surface) = Surface::new(width, height) else {
      return Ok(());
    };
    draw_settings(
      &mut surface,
      focus,
      &layout,
      scale_factor,
      style,
      HINTS,
    );
    self
      .painting
      .draw(width, height, surface.pixels().to_vec())?;

    let at = (
      screen_size.0 - margin - width as f32,
      ((screen_size.1 - height as f32) / 2.0).max(margin),
    );
    self.sprite.SetSize(size(width as f32, height as f32))?;
    self.sprite.SetOffset(Vector3 {
      X: at.0,
      Y: at.1,
      Z: 0.0,
    })?;
    self.sprite.SetIsVisible(true)?;
    self.shown = Some((layout, at));
    Ok(())
  }

  pub fn hide(&mut self) -> crate::Result<()> {
    self.shown = None;
    self.sprite.SetIsVisible(false)?;
    Ok(())
  }

  /// What is at `point`, in the screen's pixels, if on the panel.
  #[allow(clippy::cast_possible_truncation)]
  pub fn hit(&self, point: (f32, f32)) -> Option<SettingsPart> {
    let (layout, at) = self.shown.as_ref()?;
    layout.hit(
      (point.0 - at.0).floor() as i32,
      (point.1 - at.1).floor() as i32,
    )
  }
}

impl Drop for SettingsPanel {
  fn drop(&mut self) {
    if let Ok(children) = self.parent.Children() {
      let _ = children.Remove(&self.sprite);
    }
  }
}
