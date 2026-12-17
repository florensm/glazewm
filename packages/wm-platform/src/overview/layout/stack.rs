//! A deck going back into the distance: the front card large in the
//! middle, those after it behind and above it, those before it gone past
//! the viewer.

use super::{Arranged, Pose, Room};

/// The largest the front card may be, as parts of the screen's width and
/// height.
const CARD_ROOM: (f32, f32) = (0.5, 0.55);

/// Each card behind the last: across and up, as parts of the screen's
/// width and height, and back, as a part of its width.
const STEP: (f32, f32, f32) = (0.03, 0.045, 0.16);

/// How much fainter each card behind the last is.
const FADE: f32 = 0.12;

/// Cards further back than this are hidden.
const SHOWN: usize = 6;

/// Cards gone past the viewer go no nearer than this many steps, keeping
/// them in front of the viewer as they fade.
const PAST: f32 = 3.0;

/// Every card in the deck, `front` in front.
pub(super) fn arrange(
  room: &Room,
  count: usize,
  front: usize,
) -> Arranged {
  let (center_x, _) = room.center();
  let [_, top, _, height] = room.area;
  let center_y = top + (height - room.label) / 2.0;
  let scale = (CARD_ROOM.0 * room.size.0 / room.card.0)
    .min(CARD_ROOM.1 * room.size.1 / room.card.1)
    .min(1.0);
  let (width, tall) = room.size;

  #[allow(clippy::cast_precision_loss)]
  let poses = (0..count)
    .map(|index| {
      let flat = Pose::flat((center_x, center_y), scale);
      if index < front {
        let past = ((front - index) as f32).min(PAST);
        return Pose {
          z: past * STEP.2 * width,
          opacity: 0.0,
          ..flat
        };
      }
      let back = index - front;
      let behind = back as f32;
      Pose {
        x: center_x + behind * STEP.0 * width,
        y: center_y - behind * STEP.1 * tall,
        z: -behind * STEP.2 * width,
        opacity: if back <= SHOWN {
          (1.0 - behind * FADE).max(0.0)
        } else {
          0.0
        },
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
  use crate::overview::layout::tests::ROOM;

  #[test]
  fn cards_after_the_front_go_back_and_those_before_it_are_gone() {
    let poses = arrange(&ROOM, 5, 2).poses;
    assert!((poses[2].z).abs() < f32::EPSILON);
    assert!((poses[2].opacity - 1.0).abs() < f32::EPSILON);
    assert!(poses[3].z < 0.0 && poses[4].z < poses[3].z);
    assert!(poses[3].y < poses[2].y);
    assert!(poses[4].opacity < poses[3].opacity);
    assert!(poses[0].opacity == 0.0 && poses[1].opacity == 0.0);
    assert!(poses[1].z > 0.0);
  }
}
