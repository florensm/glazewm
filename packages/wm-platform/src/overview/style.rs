//! How the overview's cards are laid out, sized and moved, read from
//! `overview` in the config.

use serde::{Deserialize, Serialize};

/// How the workspaces' cards are laid out.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewLayout {
  /// Rows of cards, flat.
  #[default]
  Grid,

  /// The grid on the inside of a curved wall, like a curved monitor, each
  /// card bent with it.
  Curve,

  /// A ring turning about the upright axis, the selected card in front,
  /// each card bent to the ring.
  Carousel,

  /// A row, the selected card flat in the middle, the rest turned toward
  /// it.
  Coverflow,
}

impl OverviewLayout {
  /// Whether the selected card is brought to the front, turning the rest
  /// along.
  #[must_use]
  pub fn follows_selection(self) -> bool {
    matches!(self, Self::Carousel | Self::Coverflow)
  }

  /// Whether cards sit in rows the arrow keys move up and down.
  #[must_use]
  pub fn has_rows(self) -> bool {
    matches!(self, Self::Grid | Self::Curve)
  }

  /// Whether cards are bent, and so drawn as strips.
  #[must_use]
  pub fn bends(self) -> bool {
    matches!(self, Self::Curve | Self::Carousel)
  }
}

/// How the overview's cards are laid out, sized and moved. Lengths are
/// logical pixels.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCards {
  pub layout: OverviewLayout,

  /// Columns of the grid, from 1 to 12; 0 picks however many show the
  /// cards largest.
  pub grid_columns: u32,

  /// Space between cards, from 0 to 200.
  pub gap: f32,

  /// Space kept free along the screen's edges, from 0 to 300.
  pub margin: f32,

  /// How dark the wallpaper behind the cards turns, from 0 to 1.
  pub dim: f32,

  /// Length of the zoom in and out, in milliseconds, from 0 (instant) to
  /// 1500.
  pub duration_ms: u32,

  /// Height of a workspace's name under its card, from 8 to 40.
  pub label_size: f32,

  /// How far the card under the cursor leans toward it, in degrees, from
  /// 0 (not at all) to 15.
  pub lean: f32,
}

impl Default for OverviewCards {
  fn default() -> Self {
    Self {
      layout: OverviewLayout::default(),
      grid_columns: 0,
      gap: 40.0,
      margin: 64.0,
      dim: 0.45,
      duration_ms: 380,
      label_size: 15.0,
      lean: 6.0,
    }
  }
}

impl OverviewCards {
  /// `grid_columns`, at most 12; `None` to pick them by the room.
  #[must_use]
  pub fn clamped_grid_columns(&self) -> Option<usize> {
    usize::try_from(self.grid_columns.min(12))
      .ok()
      .filter(|columns| *columns > 0)
  }

  #[must_use]
  pub fn clamped_gap(&self) -> f32 {
    clamped(self.gap, (0.0, 200.0), Self::default().gap)
  }

  #[must_use]
  pub fn clamped_margin(&self) -> f32 {
    clamped(self.margin, (0.0, 300.0), Self::default().margin)
  }

  #[must_use]
  pub fn clamped_dim(&self) -> f32 {
    clamped(self.dim, (0.0, 1.0), Self::default().dim)
  }

  #[must_use]
  pub fn clamped_duration_ms(&self) -> u32 {
    self.duration_ms.min(1500)
  }

  #[must_use]
  pub fn clamped_label_size(&self) -> f32 {
    clamped(self.label_size, (8.0, 40.0), Self::default().label_size)
  }

  #[must_use]
  pub fn clamped_lean(&self) -> f32 {
    clamped(self.lean, (0.0, 15.0), Self::default().lean)
  }
}

/// `value` within `min` and `max`, or `fallback` if it isn't a number.
fn clamped(value: f32, (min, max): (f32, f32), fallback: f32) -> f32 {
  if value.is_finite() {
    value.clamp(min, max)
  } else {
    fallback
  }
}

#[cfg(test)]
mod tests {
  use super::OverviewCards;

  #[test]
  fn settings_are_kept_within_their_ranges() {
    let style = OverviewCards {
      grid_columns: 40,
      gap: -3.0,
      dim: f32::NAN,
      duration_ms: 9000,
      ..OverviewCards::default()
    };
    assert_eq!(style.clamped_grid_columns(), Some(12));
    assert!(style.clamped_gap().abs() < f32::EPSILON);
    assert!(
      (style.clamped_dim() - OverviewCards::default().dim).abs()
        < f32::EPSILON
    );
    assert_eq!(style.clamped_duration_ms(), 1500);
    assert_eq!(OverviewCards::default().clamped_grid_columns(), None);
  }
}
