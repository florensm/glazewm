//! How the overview looks around its cards: the selected card's outline,
//! the cards' shadows, what shows behind them, and a panel under them,
//! read from `overview.look` in the config. Lengths are logical pixels.

use serde::{Deserialize, Serialize};

use crate::Color;

/// `value` within `range`, or `default` if it isn't a number.
fn clamped(value: f32, (low, high): (f32, f32), default: f32) -> f32 {
  if value.is_finite() {
    value.clamp(low, high)
  } else {
    default
  }
}

/// A line round the selected card.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize,
)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewOutline {
  /// How thick, from 0 (none) to 12; drawn inside the card's edge.
  pub width: f32,

  /// The accent color when unset.
  pub color: Option<Color>,
}

impl OverviewOutline {
  #[must_use]
  pub fn clamped_width(&self) -> f32 {
    clamped(self.width, (0.0, 12.0), 0.0)
  }
}

/// A soft shadow under each card.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewShadow {
  /// From 0 (none) to 1.
  pub opacity: f32,

  /// How far it spreads, from 0 to 80.
  pub blur: f32,

  /// How far it falls right and down, each from -80 to 80.
  pub offset: [f32; 2],

  pub color: Color,
}

impl Default for OverviewShadow {
  fn default() -> Self {
    Self {
      opacity: 0.0,
      blur: 24.0,
      offset: [0.0, 8.0],
      color: Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
      },
    }
  }
}

impl OverviewShadow {
  #[must_use]
  pub fn clamped_opacity(&self) -> f32 {
    clamped(self.opacity, (0.0, 1.0), 0.0)
  }

  #[must_use]
  pub fn clamped_blur(&self) -> f32 {
    clamped(self.blur, (0.0, 80.0), 24.0)
  }

  #[must_use]
  pub fn clamped_offset(&self) -> (f32, f32) {
    let offset = |value: f32| clamped(value, (-80.0, 80.0), 0.0);
    (offset(self.offset[0]), offset(self.offset[1]))
  }
}

/// What shows behind the cards, under `dim`'s shade.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize,
)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewBackdrop {
  /// How much the wallpaper blurs, from 0 (sharp) to 100.
  pub blur: f32,

  /// A color in place of the wallpaper; unset for the wallpaper.
  pub color: Option<Color>,
}

impl OverviewBackdrop {
  #[must_use]
  pub fn clamped_blur(&self) -> f32 {
    clamped(self.blur, (0.0, 100.0), 0.0)
  }

  /// Whether it shows other than the plain wallpaper.
  #[must_use]
  pub fn is_set(&self) -> bool {
    self.color.is_some() || self.clamped_blur() > 0.0
  }
}

/// A rounded panel under the cards where they rest, around them all,
/// with a line of what is selected along its top.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewPanel {
  /// Its fill; unset for no panel.
  pub color: Option<Color>,

  /// Space between its edges and the cards, from 0 to 120.
  pub padding: f32,

  /// From 0 to 64.
  pub corner_radius: f32,

  /// Whether its top shows the selected window's title, or the selected
  /// workspace's name, in `text`.
  pub header: bool,

  /// Height of the header's text, from 8 to 40.
  pub header_size: f32,
}

impl Default for OverviewPanel {
  fn default() -> Self {
    Self {
      color: None,
      padding: 24.0,
      corner_radius: 20.0,
      header: false,
      header_size: 16.0,
    }
  }
}

impl OverviewPanel {
  #[must_use]
  pub fn clamped_padding(&self) -> f32 {
    clamped(self.padding, (0.0, 120.0), 24.0)
  }

  #[must_use]
  pub fn clamped_corner_radius(&self) -> f32 {
    clamped(self.corner_radius, (0.0, 64.0), 20.0)
  }

  #[must_use]
  pub fn clamped_header_size(&self) -> f32 {
    clamped(self.header_size, (8.0, 40.0), 16.0)
  }

  /// Room its header takes above the cards: its line and space under it.
  #[must_use]
  pub fn header_room(&self) -> f32 {
    if self.header {
      self.clamped_header_size() * 2.0
    } else {
      0.0
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{OverviewBackdrop, OverviewPanel, OverviewShadow};

  #[test]
  fn out_of_range_values_are_kept_in_range() {
    let shadow = OverviewShadow {
      opacity: 3.0,
      blur: f32::NAN,
      offset: [-200.0, 5.0],
      ..OverviewShadow::default()
    };
    assert!((shadow.clamped_opacity() - 1.0).abs() < f32::EPSILON);
    assert!((shadow.clamped_blur() - 24.0).abs() < f32::EPSILON);
    assert_eq!(shadow.clamped_offset(), (-80.0, 5.0));
  }

  #[test]
  fn only_a_blur_or_a_color_changes_the_backdrop() {
    assert!(!OverviewBackdrop::default().is_set());
    assert!(OverviewBackdrop {
      blur: 12.0,
      color: None
    }
    .is_set());
  }

  #[test]
  fn the_header_takes_room_only_when_shown() {
    let panel = OverviewPanel::default();
    assert!(panel.header_room().abs() < f32::EPSILON);
    let panel = OverviewPanel {
      header: true,
      ..panel
    };
    assert!((panel.header_room() - 32.0).abs() < f32::EPSILON);
  }
}
