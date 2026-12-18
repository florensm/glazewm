//! Cards where the config puts them: the front card's place, then each
//! neighbour's, the last steps repeating past the list.

use super::{facing_opacity, Arranged, Pose, Room};
use crate::overview::style::{OverviewCustomLayout, OverviewCustomPose};

/// Facings (cosines of the turn away) over which a card turning its back
/// fades out: gone edge-on, whole from about 75 degrees.
const BACK_FADE: (f32, f32) = (0.0, 0.25);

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
  swing: f32,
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
    swing: 0.0,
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
      swing: or(pose.swing, self.swing),
      orbit: or(pose.orbit, self.orbit),
      bend: or(pose.bend, self.bend),
      opacity: or(pose.opacity, self.opacity),
    }
  }

  /// Each field of this place and `other`'s through `f`.
  fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
    Self {
      x: f(self.x, other.x),
      y: f(self.y, other.y),
      z: f(self.z, other.z),
      scale: f(self.scale, other.scale),
      roll: f(self.roll, other.roll),
      tilt: f(self.tilt, other.tilt),
      turn: f(self.turn, other.turn),
      swing: f(self.swing, other.swing),
      orbit: f(self.orbit, other.orbit),
      bend: f(self.bend, other.bend),
      opacity: f(self.opacity, other.opacity),
    }
  }

  /// This place moved by `times` the change from `from` to `to`.
  fn moved(self, from: Self, to: Self, times: f32) -> Self {
    self.zip(to.zip(from, |to, from| to - from), |at, by| at + by * times)
  }

  /// Its mirror image about the screen's upright middle.
  fn mirrored(self) -> Self {
    Self {
      x: -self.x,
      roll: -self.roll,
      turn: -self.turn,
      swing: -self.swing,
      orbit: -self.orbit,
      ..self
    }
  }
}

/// The places along one side of the front card, the front one first, and
/// how many of its last steps repeat.
struct Side {
  places: Vec<Place>,
  repeat: usize,
}

impl Side {
  fn new(
    front: Place,
    poses: &[OverviewCustomPose],
    repeat: usize,
  ) -> Self {
    let mut places = Vec::with_capacity(poses.len() + 1);
    places.push(front);
    for pose in poses {
      let last = places[places.len() - 1];
      places.push(last.with(pose));
    }
    Self::of(places, repeat)
  }

  fn of(places: Vec<Place>, repeat: usize) -> Self {
    let repeat = repeat.clamp(1, (places.len() - 1).max(1));
    Self { places, repeat }
  }

  /// The place `steps` from the front card: past the list, the last
  /// `repeat` steps go round again, each round adding what one does.
  #[allow(clippy::cast_precision_loss)]
  fn at(&self, steps: usize) -> Place {
    let last = self.places.len() - 1;
    if let Some(place) = self.places.get(steps) {
      return *place;
    }
    if last == 0 {
      return self.places[0];
    }
    let start = last - self.repeat;
    let (rounds, into) =
      ((steps - last) / self.repeat, (steps - last) % self.repeat);
    self.places[last]
      .moved(self.places[start], self.places[last], rounds as f32)
      .moved(self.places[start], self.places[start + into], 1.0)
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
  let fit = room.fit(custom.clamped_card_size());
  let shown = custom.clamped_shown();
  let repeat = custom.clamped_repeat();
  let swing_center = custom.clamped_swing_center();
  let swing_center = (
    center_x + swing_center.0 * room.size.0,
    center_y + swing_center.1 * room.size.1,
  );

  let first = Place::FRONT.with(&custom.front);
  let after = Side::new(first, &custom.after, repeat);
  let before = match &custom.before {
    Some(poses) => Side::new(first, poses, repeat),
    None => Side::of(
      after.places.iter().map(|place| place.mirrored()).collect(),
      repeat,
    ),
  };

  let poses = (0..count)
    .map(|index| {
      let (place, steps) = if index >= front {
        (after.at(index - front), index - front)
      } else {
        (before.at(front - index), front - index)
      };
      let (x, y) = swung(
        (
          center_x + place.x * room.size.0,
          center_y + place.y * room.size.1,
        ),
        swing_center,
        place.swing,
      );
      let facing = place.tilt.to_radians().cos()
        * (place.turn + place.orbit).to_radians().cos();
      let opacity = if steps > shown {
        0.0
      } else if custom.hide_backs {
        place.opacity.clamp(0.0, 1.0) * facing_opacity(facing, BACK_FADE)
      } else {
        place.opacity.clamp(0.0, 1.0)
      };
      Pose {
        x,
        y,
        z: place.z * room.size.0,
        scale: fit * place.scale.clamp(0.0, 4.0),
        roll: place.roll + place.swing,
        rot_x: place.tilt,
        rot_y: place.turn,
        orbit: place.orbit,
        bend: place.bend.clamp(-360.0, 360.0),
        opacity,
        ..Pose::flat((center_x, center_y), fit)
      }
    })
    .collect();
  Arranged {
    poses,
    columns: custom.clamped_columns(count),
  }
}

/// `point` turned `degrees` clockwise on screen about `center`.
fn swung(
  point: (f32, f32),
  center: (f32, f32),
  degrees: f32,
) -> (f32, f32) {
  let (sin, cos) = degrees.to_radians().sin_cos();
  let (dx, dy) = (point.0 - center.0, point.1 - center.1);
  (
    center.0 + dx * cos - dy * sin,
    center.1 + dx * sin + dy * cos,
  )
}

#[cfg(test)]
mod tests {
  use super::arrange;
  use crate::overview::{
    layout::{corners, tests::ROOM},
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
  fn the_last_steps_repeat_as_a_pattern() {
    // Up, then down, then round again: a zigzag.
    let custom = OverviewCustomLayout {
      repeat: 2,
      after: vec![
        OverviewCustomPose {
          x: Some(0.1),
          y: Some(-0.1),
          ..OverviewCustomPose::default()
        },
        OverviewCustomPose {
          x: Some(0.2),
          y: Some(0.0),
          ..OverviewCustomPose::default()
        },
      ],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 7, 0).poses;
    let (middle_x, middle_y) = (ROOM.center().0, poses[0].y);
    for (index, (x, y)) in [
      (3, (0.3, -0.1)),
      (4, (0.4, 0.0)),
      (5, (0.5, -0.1)),
      (6, (0.6, 0.0)),
    ] {
      let pose = poses[index];
      assert!(close(pose.x, middle_x + x * ROOM.size.0), "{index}");
      assert!(close(pose.y, middle_y + y * ROOM.size.1), "{index}");
    }
  }

  #[test]
  fn swinging_turns_cards_about_the_center_and_rolls_them() {
    let custom = OverviewCustomLayout {
      swing_center: [0.0, 1.0],
      after: vec![OverviewCustomPose {
        swing: Some(90.0),
        ..OverviewCustomPose::default()
      }],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 2, 0).poses;
    let (front, swung) = (poses[0], poses[1]);
    let radius = ROOM.size.1;
    // A quarter turn clockwise about a point a screen below: to its right,
    // level with it.
    assert!(close(swung.x, front.x + radius));
    assert!(close(swung.y, front.y + radius));
    assert!(close(swung.roll, 90.0));
  }

  /// A hand of cards fanned out about a point two screens below, the
  /// front one upright and raised, as docs/config/Overview.md shows it.
  fn fan() -> OverviewCustomLayout {
    OverviewCustomLayout {
      card_size: [0.34, 0.4],
      shown: 4,
      front: OverviewCustomPose {
        y: Some(-0.04),
        ..OverviewCustomPose::default()
      },
      after: vec![
        OverviewCustomPose {
          y: Some(0.0),
          swing: Some(4.0),
          ..OverviewCustomPose::default()
        },
        OverviewCustomPose {
          swing: Some(8.0),
          ..OverviewCustomPose::default()
        },
      ],
      ..OverviewCustomLayout::default()
    }
  }

  #[test]
  fn a_fan_keeps_its_front_card_upright_and_highest() {
    let poses = arrange(&fan(), &ROOM, 7, 3).poses;
    let front = poses[3];
    assert!(front.roll.abs() < f32::EPSILON);
    assert!(close(front.x, ROOM.center().0));
    for (index, pose) in poses.iter().enumerate().filter(|(i, _)| *i != 3)
    {
      assert!(pose.y > front.y, "{index}");
      // Turned away from the middle, on its own side.
      assert_eq!(pose.roll > 0.0, index > 3, "{index}");
      assert_eq!(pose.x > front.x, index > 3, "{index}");
    }
    // Each further card turns by the same step about the center.
    assert!(close(poses[6].roll - poses[5].roll, 4.0));
    assert!(close(poses[5].roll - poses[4].roll, 4.0));
  }

  #[test]
  fn a_fan_shows_only_cards_on_screen() {
    for pose in arrange(&fan(), &ROOM, 12, 0).poses {
      if pose.opacity > 0.0 {
        let quad = corners(&pose, &ROOM).expect("in front");
        let (left, right) =
          (quad[0].0.min(quad[3].0), quad[1].0.max(quad[2].0));
        assert!(left >= -1.0 && right <= ROOM.size.0 + 1.0, "{quad:?}");
      }
    }
  }

  #[test]
  fn cards_turned_away_fade_unless_backs_show() {
    let custom = OverviewCustomLayout {
      after: vec![OverviewCustomPose {
        orbit: Some(60.0),
        ..OverviewCustomPose::default()
      }],
      ..OverviewCustomLayout::default()
    };
    let poses = arrange(&custom, &ROOM, 4, 0).poses;
    assert!(close(poses[1].opacity, 1.0));
    // At 120 and 180 degrees round, their backs are toward the viewer.
    assert!(close(poses[2].opacity, 0.0) && close(poses[3].opacity, 0.0));
    let shown = OverviewCustomLayout {
      hide_backs: false,
      ..custom
    };
    assert!(close(arrange(&shown, &ROOM, 4, 0).poses[3].opacity, 1.0));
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
