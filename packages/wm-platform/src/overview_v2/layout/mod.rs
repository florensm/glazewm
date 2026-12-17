//! Where each workspace's card goes, as plain numbers, so layouts and
//! hit-testing can be tested without a screen.
//!
//! A card is its workspace's working area at full size, placed by a 4x4
//! matrix: at `Pose::real` it covers that area exactly, which the zoom in
//! and out goes from and to.

mod grid;

use super::{
  math::{self, Matrix},
  style::{OverviewV2Layout, OverviewV2Style},
};

/// How far the viewer sits from the screen, in screen widths: nearer bends
/// turned cards more.
const VIEW_DISTANCE: f32 = 1.3;

/// One card's place: its middle (`x`, `y`, `z`, in screen pixels, positive
/// `z` toward the viewer), its scale, turns in degrees, and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
  pub x: f32,
  pub y: f32,
  pub z: f32,
  pub scale: f32,
  pub rot_x: f32,
  pub rot_y: f32,
  pub opacity: f32,
}

impl Pose {
  /// Flat at `center`, `scale` times its size.
  pub fn flat(center: (f32, f32), scale: f32) -> Self {
    Self {
      x: center.0,
      y: center.1,
      z: 0.0,
      scale,
      rot_x: 0.0,
      rot_y: 0.0,
      opacity: 1.0,
    }
  }

  /// Exactly over the area it shows, whose middle is `center`.
  pub fn real(center: (f32, f32)) -> Self {
    Self::flat(center, 1.0)
  }
}

/// A screen the cards are laid out on, in its own pixels from its
/// top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
  /// The whole screen.
  pub size: (f32, f32),

  /// A card's size at scale 1: the working area's.
  pub card: (f32, f32),

  /// Where the cards go: the screen less its margins and what is kept
  /// clear above them.
  pub area: [f32; 4],

  /// Between cards.
  pub gap: f32,

  /// Under each card, for its name.
  pub label: f32,
}

impl Room {
  /// The room on a screen of `size` with working area `card`, laid out by
  /// `style` at `scale_factor`, keeping `top` clear (e.g. for a search
  /// box).
  pub fn new(
    size: (f32, f32),
    card: (f32, f32),
    style: &OverviewV2Style,
    scale_factor: f32,
    top: f32,
  ) -> Self {
    let px = |logical: f32| logical * scale_factor;
    let margin = px(style.clamped_margin());
    let area = [
      margin,
      margin + top,
      (size.0 - 2.0 * margin).max(1.0),
      (size.1 - 2.0 * margin - top).max(1.0),
    ];

    Self {
      size,
      card,
      area,
      gap: px(style.clamped_gap()),
      label: px(label_height(style)),
    }
  }

  pub fn center(&self) -> (f32, f32) {
    (self.size.0 / 2.0, self.size.1 / 2.0)
  }

  fn view_distance(&self) -> f32 {
    VIEW_DISTANCE * self.size.0
  }
}

/// Room a card's name takes under it, in logical pixels: its line and the
/// space above it.
pub(super) fn label_height(style: &OverviewV2Style) -> f32 {
  style.clamped_label_size() * 2.0
}

/// The cards' poses in a layout.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arranged {
  pub poses: Vec<Pose>,

  /// Cards per row, which the arrow keys move up and down by.
  pub columns: usize,
}

/// Each of `count` cards' pose in `style`'s layout on `room`.
pub(super) fn arrange(
  style: &OverviewV2Style,
  room: &Room,
  count: usize,
) -> Arranged {
  match style.layout {
    OverviewV2Layout::Grid => {
      grid::arrange(room, count, style.clamped_grid_columns())
    }
  }
}

/// The perspective every card is seen in, from in front of the screen's
/// middle.
pub(super) fn view_matrix(room: &Room) -> Matrix {
  let (center_x, center_y) = room.center();
  math::perspective(center_x, center_y, room.view_distance())
}

#[cfg(test)]
pub(super) mod tests {
  use super::{Pose, Room};

  pub const ROOM: Room = Room {
    size: (2560.0, 1440.0),
    card: (2560.0, 1392.0),
    area: [64.0, 64.0, 2432.0, 1312.0],
    gap: 40.0,
    label: 30.0,
  };

  /// A flat card's corners on screen, clockwise from its top left.
  pub fn corners(pose: &Pose, room: &Room) -> [(f32, f32); 4] {
    let (half_width, half_height) = (
      room.card.0 * pose.scale / 2.0,
      room.card.1 * pose.scale / 2.0,
    );
    let (left, right) = (pose.x - half_width, pose.x + half_width);
    let (top, bottom) = (pose.y - half_height, pose.y + half_height);
    [(left, top), (right, top), (right, bottom), (left, bottom)]
  }
}
