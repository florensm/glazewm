//! Cards where the config puts them: the front card's place, then each
//! neighbour's, the last step repeating past the list.

use super::{Arranged, Pose, Room};
use crate::overview::style::{OverviewCustomLayout, OverviewCustomPose};

/// A card's place as `OverviewCustomPose` has it, every field set.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
  x: f32,
  y: f32,
  z: f32,
  scale: f32,
  roll: f32,
  tilt: f32,
  turn: f32,
  orbit: f32,
  bend: f32,
  opacity: f32,
}

impl Place {
  const FRONT: Self = Self {
    x: 0.0,
    y: 0.0,
    z: 0.0,
    scale: 1.0,
    roll: 0.0,
    tilt: 0.0,
    turn: 0.0,
    orbit: 0.0,
    bend: 0.0,
    opacity: 1.0,
  };

  /// `pose`'s fields over this place's, which keeps those `pose` leaves
  /// unset or sets to something not a number.
  fn with(self, pose: &OverviewCustomPose) -> Self {
    let or = |value: Option<f32>, kept: f32| {
      value.filter(|value| value.is_finite()).unwrap_or(kept)
    };
    Self {
      x: or(pose.x, self.x),
      y: or(pose.y, self.y),
      z: or(pose.z, self.z),
      scale: or(pose.scale, self.scale),
      roll: or(pose.roll, self.roll),
      tilt: or(pose.tilt, self.tilt),
      turn: or(pose.turn, self.turn),
      orbit: or(pose.orbit, self.orbit),
      bend: or(pose.bend, self.bend),
      opacity: or(pose.opacity, self.opacity),
    }
  }

  /// This place moved on `times` steps from `from` to it.
  fn beyond(self, from: Self, times: f32) -> Self {
    let on = |to: f32, from: f32| to + (to - from) * times;
    Self {
      x: on(self.x, from.x),
      y: on(self.y, from.y),
      z: on(self.z, from.z),
      scale: on(self.scale, from.scale),
      roll: on(self.roll, from.roll),
      tilt: on(self.tilt, from.tilt),
      turn: on(self.turn, from.turn),
      orbit: on(self.orbit, from.orbit),
      bend: on(self.bend, from.bend),
      opacity: on(self.opacity, from.opacity),
    }
  }

  /// Its mirror image about the screen's upright middle.
  fn mirrored(self) -> Self {
    Self {
      x: -self.x,
      roll: -self.roll,
      turn: -self.turn,
      orbit: -self.orbit,
      ..self
    }
  }
}

/// The places along one side of the front card, the front one first.
struct Side(Vec<Place>);

impl Side {
  fn new(front: Place, poses: &[OverviewCustomPose]) -> Self {
    let mut places = Vec::with_capacity(poses.len() + 1);
    places.push(front);
    for pose in poses {
      let last = places[places.len() - 1];
      places.push(last.with(pose));
    }
    Self(places)
  }

  /// The place `steps` from the front card, the last step repeating
  /// past the list.
  #[allow(clippy::cast_precision_loss)]
  fn at(&self, steps: usize) -> Place {
    let last = self.0.len() - 1;
    match self.0.get(steps) {
      Some(place) => *place,
      None if last == 0 => self.0[0],
      None => self.0[last].beyond(self.0[last - 1], (steps - last) as f32),
    }
  }
}

/// Every card where `custom` puts it: `front` in front if it follows the
/// selection, else the first card.
pub(super) fn arrange(
  custom: &OverviewCustomLayout,
  room: &Room,
  count: usize,
  front: usize,
) -> Arranged {
  let front = if custom.follow_selection { front } else { 0 };
  let (center_x, _) = room.center();
  let [_, top, _, height] = room.area;
  let center_y = top + (height - room.label) / 2.0;
  let (part_x, part_y) = custom.clamped_card_size();
  let fit = (part_x * room.size.0 / room.card.0)
    .min(part_y * room.size.1 / room.card.1)
    .min(1.0);
  let shown = custom.clamped_shown();

  let first = Place::FRONT.with(&custom.front);
  let after = Side::new(first, &custom.after);
  let before = match &custom.before {
    Some(poses) => Side::new(first, poses),
    None => Side(after.0.iter().map(|place| place.mirrored()).collect()),
  };

  let poses = (0..count)
    .map(|index| {
      let (place, steps) = if index >= front {
        (after.at(index - front), index - front)
      } else {
        (before.at(front - index), front - index)
      };
      Pose {
        x: center_x + place.x * room.size.0,
        y: center_y + place.y * room.size.1,
        z: place.z * room.size.0,
        scale: fit * place.scale.clamp(0.0, 4.0),
        roll: place.roll,
        rot_x: place.tilt,
        rot_y: place.turn,
        orbit: place.orbit,
        bend: place.bend.clamp(-360.0, 360.0),
        opacity: if steps <= shown {
          place.opacity.clamp(0.0, 1.0)
        } else {
          0.0
        },
        ..Pose::flat((center_x, center_y), fit)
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
  use crate::overview::{
    layout::tests::ROOM,
    style::{OverviewCustomLayout, OverviewCustomPose},
  };

  fn pose(x: f32, z: f32, turn: f32) -> OverviewCustomPose {
    OverviewCustomPose {
      x: Some(x),
      z: Some(z),
      turn: Some(turn),
      ..OverviewCustomPose::default()
    }
  }

  fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
  }

  #[test]
  fn the_front_card_sits_in_the_middle_at_its_size() {
    let custom = OverviewCustomLayout {
      card_size: [0.5, 1.0],
      ..OverviewCustomLayout::default()
    };
    let front = arrange(&custom, &ROOM, 5, 2).poses[2];
    assert!(close(front.x, ROOM.center().0));
    assert!(close(front.scale * ROOM.card.0, 0.5 * ROOM.size.0));
    assert!(close(front.opacity, 1.0));
  }

  #[test]
  fn unset_fields_keep_the_place_before_and_the_last_step_repeats() {
    let custom = OverviewCustomLayout {
      after: vec![
        pose(0.2, -0.1, -40.0),
        OverviewCustomPose {
          x: Some(0.3),
          ..OverviewCustomPose::default()
        },
      ],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 6, 0).poses;
    let width = ROOM.size.0;
    let middle = ROOM.center().0;
    for (index, x) in [(1, 0.2), (2, 0.3), (3, 0.4), (4, 0.5)] {
      assert!(close(poses[index].x, middle + x * width), "{index}");
      assert!(close(poses[index].z, -0.1 * width), "{index}");
      assert!(close(poses[index].rot_y, -40.0), "{index}");
    }
  }

  #[test]
  fn cards_before_mirror_those_after_unless_set() {
    let custom = OverviewCustomLayout {
      after: vec![pose(0.25, -0.2, -50.0)],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 3, 1).poses;
    let middle = ROOM.center().0;
    assert!(close(poses[0].x - middle, middle - poses[2].x));
    assert!(close(poses[0].rot_y, 50.0) && close(poses[2].rot_y, -50.0));
    assert!(close(poses[0].z, poses[2].z));

    let gone = OverviewCustomLayout {
      before: Some(vec![OverviewCustomPose {
        z: Some(0.3),
        opacity: Some(0.0),
        ..OverviewCustomPose::default()
      }]),
      ..custom
    };
    let poses = arrange(&gone, &ROOM, 3, 1).poses;
    assert!(close(poses[0].x, middle));
    assert!(close(poses[0].opacity, 0.0));
  }

  #[test]
  fn cards_past_shown_hide() {
    let custom = OverviewCustomLayout {
      shown: 2,
      ..OverviewCustomLayout::default()
    };
    // Three before the front card and two after it.
    let opacities = arrange(&custom, &ROOM, 6, 3)
      .poses
      .iter()
      .map(|pose| pose.opacity)
      .collect::<Vec<_>>();
    assert_eq!(opacities, [0.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
  }

  #[test]
  fn a_fade_repeats_and_stops_at_unseen() {
    let custom = OverviewCustomLayout {
      after: vec![OverviewCustomPose {
        opacity: Some(0.6),
        ..OverviewCustomPose::default()
      }],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 5, 0).poses;
    assert!(close(poses[1].opacity, 0.6));
    assert!(close(poses[2].opacity, 0.2));
    assert!(close(poses[3].opacity, 0.0) && close(poses[4].opacity, 0.0));
  }

  #[test]
  fn without_following_the_selection_the_first_card_is_in_front() {
    let custom = OverviewCustomLayout {
      follow_selection: false,
      ..OverviewCustomLayout::default()
    };
    assert_eq!(
      arrange(&custom, &ROOM, 4, 0).poses,
      arrange(&custom, &ROOM, 4, 3).poses
    );
  }

  #[test]
  fn values_not_numbers_keep_the_place_before() {
    let custom = OverviewCustomLayout {
      after: vec![pose(f32::NAN, f32::INFINITY, -30.0)],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 2, 0).poses;
    assert!(close(poses[1].x, ROOM.center().0));
    assert!(close(poses[1].z, 0.0));
    assert!(close(poses[1].rot_y, -30.0));
  }
}
