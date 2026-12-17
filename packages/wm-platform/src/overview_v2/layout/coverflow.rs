//! A row of cards, the front one flat in the middle, the rest turned
//! toward it on either side.

use super::{Arranged, Pose, Room};

/// The largest the front card may be, as parts of the screen's width and
/// height.
const CARD_ROOM: (f32, f32) = (0.5, 0.55);

/// How far the side cards turn toward the middle, in degrees.
const TURN: f32 = 55.0;

/// Cards further than this from the front one are hidden.
const SHOWN: f32 = 6.0;

/// Every card in a row, `front` in the middle.
pub(super) fn arrange(
  room: &Room,
  count: usize,
  front: usize,
) -> Arranged {
  let (center_x, _) = room.center();
  let [_, top, _, height] = room.area;
  let center_y = top + (height - room.label) / 2.0;
  let width = room.size.0;
  let scale = (CARD_ROOM.0 * width / room.card.0)
    .min(CARD_ROOM.1 * room.size.1 / room.card.1)
    .min(1.0);

  #[allow(clippy::cast_precision_loss)]
  let poses = (0..count)
    .map(|index| {
      let offset = index as f32 - front as f32;
      let (side, away) = (offset.signum(), offset.abs());
      let flat = Pose::flat((center_x, center_y), scale);
      if away < 0.5 {
        return flat;
      }
      Pose {
        x: center_x + side * width * (0.27 + 0.075 * (away - 1.0)),
        z: -0.22 * width,
        // Each side turns to face the middle.
        rot_y: -side * TURN,
        opacity: if away <= SHOWN { 1.0 } else { 0.0 },
        ..flat
      }
    })
    .collect();
  Arranged {
    poses,
    columns: count.max(1),
  }
}

#[cfg(test)]
mod tests {
  use super::arrange;
  use crate::overview_v2::layout::tests::ROOM;

  #[test]
  fn the_front_card_is_flat_in_the_middle_and_the_rest_face_it() {
    let poses = arrange(&ROOM, 7, 3).poses;
    let middle = ROOM.center().0;
    assert_eq!(
      (poses[3].x, poses[3].rot_y, poses[3].z),
      (middle, 0.0, 0.0)
    );
    // Left of the front faces right, toward it, and the other way round.
    assert!(poses[2].rot_y > 0.0 && poses[4].rot_y < 0.0);
    assert!(poses[2].x < middle && poses[4].x > middle);
  }
}
