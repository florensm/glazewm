//! A hand of cards fanned out about a point below the screen, the front
//! one upright and raised.

use super::{Arranged, Pose, Room};

/// The largest a card may be, as parts of the screen's width and height.
const CARD_ROOM: (f32, f32) = (0.34, 0.4);

/// The fan's radius, in screen heights.
const RADIUS: f32 = 2.0;

/// Arc between neighbours, as a part of a card's width.
const SPACING: f32 = 0.55;

/// How far the front card rises above the hand, as a part of the screen's
/// height.
const LIFT: f32 = 0.04;

/// Every card in the hand, `front` upright in the middle; those that
/// would leave the screen's sides hidden.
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
  let (width, tall) = (room.card.0 * scale, room.card.1 * scale);
  let radius = RADIUS * room.size.1;
  let pivot = (center_x, center_y + radius);

  // Kept to angles whose cards stay on screen: a card turned by `a`
  // reaches `radius * sin a + width / 2 * cos a + tall / 2 * sin a` from
  // the middle, which `cos a <= 1` bounds.
  let widest = ((room.size.0 / 2.0 - width / 2.0).max(0.0)
    / (radius + tall / 2.0))
    .min(1.0)
    .asin();
  let step = (SPACING * width / radius).min(widest / 4.0);

  #[allow(clippy::cast_precision_loss)]
  let poses = (0..count)
    .map(|index| {
      let offset = index as f32 - front as f32;
      let angle = offset * step;
      let is_front = offset.abs() < 0.5;
      Pose {
        x: pivot.0 + radius * angle.sin(),
        y: pivot.1
          - radius * angle.cos()
          - if is_front { LIFT * room.size.1 } else { 0.0 },
        roll: angle.to_degrees(),
        opacity: if angle.abs() <= widest + 1e-4 {
          1.0
        } else {
          0.0
        },
        ..Pose::flat((center_x, center_y), scale)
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
  use crate::overview::layout::{
    corners,
    tests::{on_screen, ROOM},
  };

  #[test]
  fn the_front_card_stands_upright_and_highest_the_rest_fan_out() {
    let poses = arrange(&ROOM, 7, 3).poses;
    let front = poses[3];
    assert!(front.roll.abs() < f32::EPSILON);
    assert!((front.x - ROOM.center().0).abs() < 0.01);
    for (index, pose) in poses.iter().enumerate().filter(|(i, _)| *i != 3)
    {
      assert!(pose.y > front.y, "{index}");
      // Turned away from the middle, on its own side.
      assert_eq!(pose.roll > 0.0, index > 3);
      assert_eq!(pose.x > front.x, index > 3);
    }
  }

  #[test]
  fn shown_cards_stay_on_screen() {
    for pose in arrange(&ROOM, 12, 0).poses {
      if pose.opacity > 0.0 {
        let quad = corners(&pose, &ROOM).expect("in front");
        let (left, right) =
          (quad[0].0.min(quad[3].0), quad[1].0.max(quad[2].0));
        assert!(left >= -1.0 && right <= ROOM.size.0 + 1.0, "{quad:?}");
      }
    }
    assert!(on_screen(
      &corners(&arrange(&ROOM, 3, 1).poses[1], &ROOM).expect("in front")
    ));
  }
}
