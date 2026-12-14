use serde::{Deserialize, Serialize};

/// Corner style of a window's frame.
///
/// Only has an effect on Windows 11.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
  #[default]
  Default,
  Square,
  Rounded,
  SmallRounded,
}

impl CornerStyle {
  /// Approximate on-screen corner radius, in physical pixels, that
  /// Windows 11 renders for this style via
  /// `DWMWA_WINDOW_CORNER_PREFERENCE` on a monitor whose DPI scale is
  /// `dpi_scale`.
  ///
  /// Windows exposes no API for the actual radius -- the values at 100%
  /// scaling are community-measured approximations, which Windows scales
  /// linearly with DPI (8px at 100%, 12px at 150%). Used to match the
  /// overlays' corner radius to the real managed window's rendered
  /// corners, so the two don't visually mismatch.
  #[must_use]
  pub fn radius_px(&self, dpi_scale: f32) -> f32 {
    let unscaled = match self {
      CornerStyle::Square => 0.0,
      CornerStyle::SmallRounded => 4.0,
      CornerStyle::Default | CornerStyle::Rounded => 8.0,
    };

    unscaled * dpi_scale
  }
}
