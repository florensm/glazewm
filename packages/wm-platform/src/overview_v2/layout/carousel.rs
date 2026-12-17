//! A ring of cards turning about the upright axis, the front one facing
//! the viewer.

use super::{Arranged, Pose, Room};

/// The largest a card may be on the ring, as parts of the screen's width
/// and height.
const CARD_ROOM: (f32, f32) = (0.36, 0.42);

/// Space between neighbours on the ring, as a part of a card's width.
const SPACING: f32 = 1.08;

/// Every card on the ring, `front` turned to the front; the rest after it
/// to its right, wrapping round the back if they fill the ring.
pub(super) fn arrange(
  room: &Room,
  count: usize,
  front: usize,
) -> Arranged {
  let (center_x, _) = room.center();
  let [_, top, _, height] = room.area;
  let scale = (CARD_ROOM.0 * room.size.0 / room.card.0)
    .min(CARD_ROOM.1 * room.size.1 / room.card.1)
    .min(1.0);
  let radius = room.ring_radius();
  let (step, is_whole) = ring_step(room.card.0 * scale, radius, count);

  #[allow(clippy::cast_precision_loss)]
  let poses = (0..count)
    .map(|index| {
      let mut offset = index as f32 - front as f32;
      if is_whole {
        offset -= count as f32 * (offset / count as f32).round();
      }
      let orbit = offset * step;
      Pose {
        orbit,
        // Bent to the ring, so the cards make one cylinder.
        bend: -(room.card.0 * scale / radius).to_degrees(),
        opacity: ring_opacity(orbit),
        ..Pose::flat((center_x, top + (height - room.label) / 2.0), scale)
      }
    })
    .collect();
  Arranged {
    poses,
    columns: count.max(1),
  }
}

/// The angle between neighbours of `width` on a ring of `radius`, in
/// degrees, and whether `count` of them fill the ring.
#[allow(clippy::cast_precision_loss)]
fn ring_step(width: f32, radius: f32, count: usize) -> (f32, bool) {
  let chord = (SPACING * width / (2.0 * radius.max(1.0))).min(1.0);
  let step = 2.0 * chord.asin().to_degrees();
  let whole = 360.0 / count.max(1) as f32;
  if step >= whole {
    (whole, true)
  } else {
    (step, false)
  }
}

/// Cards fade as they turn past the ring's side, gone before their backs
/// would show.
fn ring_opacity(orbit: f32) -> f32 {
  let facing = orbit.to_radians().cos();
  let (gone, full) = (-0.17, 0.5);
  let t = ((facing - gone) / (full - gone)).clamp(0.0, 1.0);
  t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
  use super::arrange;
  use crate::overview_v2::layout::{
    corners,
    tests::{on_screen, ROOM},
  };

  #[test]
  fn the_front_card_faces_the_viewer_in_the_middle() {
    let poses = arrange(&ROOM, 8, 5).poses;
    assert!(poses[5].orbit.abs() < 1e-4);
    assert!((poses[5].opacity - 1.0).abs() < 1e-4);
    let quad = corners(&poses[5], &ROOM).expect("in front");
    assert!(on_screen(&quad));
    let middle = f32::midpoint(quad[0].0, quad[1].0);
    assert!((middle - ROOM.center().0).abs() < 1.0);
  }

  #[test]
  fn a_full_ring_wraps_and_hides_its_back() {
    let poses = arrange(&ROOM, 12, 0).poses;
    assert!(poses.iter().all(|pose| pose.orbit.abs() <= 180.0 + 1e-3));
    assert!(poses.iter().any(|pose| pose.opacity < 1e-3));
    // The card after the front one turns to its right.
    assert!(poses[1].orbit > 0.0 && poses[11].orbit < 0.0);
  }
}
