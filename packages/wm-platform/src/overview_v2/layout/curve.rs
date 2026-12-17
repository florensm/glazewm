//! The grid on the inside of an upright cylinder in front of the viewer,
//! like a curved monitor.

use super::{grid, Arranged, Pose, Room};

/// The wall's radius, in screen widths: smaller bends it more.
const CURVE_RADIUS: f32 = 0.8;

/// How much smaller than the grid's the cards are, as the wall's sides
/// come nearer and so look larger.
const SHRINK: f32 = 0.92;

/// The grid's cards wrapped onto the wall: each keeps its place along it,
/// turns to face the middle and bends with it.
pub(super) fn arrange(
  room: &Room,
  count: usize,
  columns: Option<usize>,
) -> Arranged {
  let flat = grid::arrange(room, count, columns);
  let (center_x, center_y) = room.center();
  let radius = CURVE_RADIUS * room.size.0;

  let poses = flat
    .poses
    .into_iter()
    .map(|pose| {
      let angle = (pose.x - center_x) / radius;
      let scale = pose.scale * SHRINK;
      Pose {
        x: center_x + radius * angle.sin(),
        // Pulled toward the middle row too, as the shrink leaves room.
        y: center_y + (pose.y - center_y) * SHRINK,
        z: radius * (1.0 - angle.cos()),
        scale,
        rot_y: -angle.to_degrees(),
        bend: (room.card.0 * scale / radius).to_degrees(),
        ..pose
      }
    })
    .collect();
  Arranged {
    poses,
    columns: flat.columns,
  }
}

#[cfg(test)]
mod tests {
  use super::arrange;
  use crate::overview_v2::layout::{
    corners,
    tests::{on_screen, ROOM},
  };

  #[test]
  fn the_curve_stays_on_screen_and_faces_the_middle() {
    let middle = ROOM.center().0;
    for count in 1..=12 {
      for pose in arrange(&ROOM, count, None).poses {
        let quad = corners(&pose, &ROOM).expect("in front");
        assert!(on_screen(&quad), "{count} cards: {quad:?}");
        // Left of the middle turns right, toward it, and the other way.
        assert!(pose.rot_y * (pose.x - middle) <= 0.0);
        assert!(pose.bend > 0.0);
      }
    }
  }
}
