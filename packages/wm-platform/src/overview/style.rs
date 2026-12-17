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

  /// A hand of cards fanned out from below the screen, the selected one
  /// upright and raised.
  Fan,

  /// A deck going back into the distance, the selected card in front and
  /// those before it gone past.
  Stack,
}

impl OverviewLayout {
  /// Whether the selected card is brought to the front, turning the rest
  /// along.
  #[must_use]
  pub fn follows_selection(self) -> bool {
    matches!(
      self,
      Self::Carousel | Self::Coverflow | Self::Fan | Self::Stack
    )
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

/// How the overview comes in over the desktop and goes again.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewTransition {
  /// The desktop shrinks into its card, and the card grows back into it.
  #[default]
  Zoom,

  /// The cards fade in where they rest, growing a little.
  Fade,

  /// The cards rise from below as they fade in, and sink as they go.
  Rise,

  /// At once.
  None,
}

/// An easing curve's shape, by name.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewEasingPreset {
  /// A soft start and a long, gentle settle.
  #[default]
  Smooth,

  /// Most of the way at once, then settling.
  Snappy,

  /// Slow at both ends.
  Gentle,

  /// Even speed throughout.
  Linear,
}

/// The curve motions ease along: a preset, or a CSS-style cubic Bézier's
/// control points `[x1, y1, x2, y2]`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OverviewEasing {
  Preset(OverviewEasingPreset),
  Custom([f32; 4]),
}

impl Default for OverviewEasing {
  fn default() -> Self {
    Self::Preset(OverviewEasingPreset::default())
  }
}

impl OverviewEasing {
  /// Its control points; a custom curve's `x`s kept within 0 and 1, as
  /// composition needs them, and the default for points not numbers.
  #[must_use]
  pub fn points(self) -> [f32; 4] {
    match self {
      Self::Preset(OverviewEasingPreset::Smooth) => [0.25, 0.1, 0.0, 1.0],
      Self::Preset(OverviewEasingPreset::Snappy) => [0.16, 1.0, 0.3, 1.0],
      Self::Preset(OverviewEasingPreset::Gentle) => [0.45, 0.0, 0.25, 1.0],
      Self::Preset(OverviewEasingPreset::Linear) => [0.0, 0.0, 1.0, 1.0],
      Self::Custom(points) if points.iter().all(|p| p.is_finite()) => [
        points[0].clamp(0.0, 1.0),
        points[1].clamp(-2.0, 3.0),
        points[2].clamp(0.0, 1.0),
        points[3].clamp(-2.0, 3.0),
      ],
      Self::Custom(_) => Self::default().points(),
    }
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

  /// Length of the opening and of moves within the overview, in
  /// milliseconds, from 0 (instant) to 1500.
  pub duration_ms: u32,

  /// Length of the closing, as `duration_ms`; `None` for the same.
  pub close_duration_ms: Option<u32>,

  /// How it comes in and goes.
  pub transition: OverviewTransition,

  /// The curve its motions ease along.
  pub easing: OverviewEasing,

  /// Height of a workspace's name under its card, from 8 to 40.
  pub label_size: f32,

  /// How far the card under the cursor leans toward it, in degrees, from
  /// 0 (not at all) to 15.
  pub lean: f32,

  /// How dark the other cards turn while one is selected, from 0 (not at
  /// all) to 0.8.
  pub selection_dim: f32,

  /// Whether each card has its workspace's name under it.
  pub show_labels: bool,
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
      close_duration_ms: None,
      transition: OverviewTransition::default(),
      easing: OverviewEasing::default(),
      label_size: 15.0,
      lean: 6.0,
      selection_dim: 0.28,
      show_labels: true,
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

  /// Length of moves within the overview.
  #[must_use]
  pub fn clamped_duration_ms(&self) -> u32 {
    self.duration_ms.min(1500)
  }

  /// Length of the opening, or of the closing if `is_closing`.
  #[must_use]
  pub fn transition_ms(&self, is_closing: bool) -> u32 {
    if self.transition == OverviewTransition::None {
      return 0;
    }
    if is_closing {
      self.close_duration_ms.unwrap_or(self.duration_ms).min(1500)
    } else {
      self.clamped_duration_ms()
    }
  }

  #[must_use]
  pub fn clamped_selection_dim(&self) -> f32 {
    clamped(
      self.selection_dim,
      (0.0, 0.8),
      Self::default().selection_dim,
    )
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
  use super::{OverviewCards, OverviewEasing, OverviewTransition};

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

  #[test]
  fn closing_takes_its_own_length_or_the_opening_one() {
    let style = OverviewCards {
      duration_ms: 300,
      close_duration_ms: Some(200),
      ..OverviewCards::default()
    };
    assert_eq!(style.transition_ms(false), 300);
    assert_eq!(style.transition_ms(true), 200);
    let same = OverviewCards {
      close_duration_ms: None,
      ..style
    };
    assert_eq!(same.transition_ms(true), 300);
    let none = OverviewCards {
      transition: OverviewTransition::None,
      ..style
    };
    assert_eq!(none.transition_ms(false), 0);
    // Moves within the overview keep theirs.
    assert_eq!(none.clamped_duration_ms(), 300);
  }

  #[test]
  fn custom_easings_keep_their_xs_within_bounds() {
    assert_eq!(
      OverviewEasing::Custom([0.2, 1.4, 1.5, 1.0]).points(),
      [0.2, 1.4, 1.0, 1.0]
    );
    assert_eq!(
      OverviewEasing::Custom([f32::NAN, 0.0, 0.0, 1.0]).points(),
      OverviewEasing::default().points()
    );
  }
}
