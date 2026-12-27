use serde::{Deserialize, Serialize};

/// Where a window's border is drawn.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum BorderPosition {
  /// Around the window, from behind it.
  #[default]
  Outside,
  /// Over the window's own edge, in front of it, taking no room around
  /// it.
  Inside,
}

impl BorderPosition {
  /// How far a border `width` wide reaches out past the window's edge.
  #[must_use]
  pub fn outset(self, width: f32) -> f32 {
    match self {
      Self::Outside => width,
      Self::Inside => 0.0,
    }
  }
}
