//! Where each workspace's card goes, as plain numbers, so layouts and
//! hit-testing can be tested without a screen.
//!
//! A card is its workspace's working area at full size, placed by a 4x4
//! matrix: at `Pose::real` it covers that area exactly, which the zoom in
//! and out goes from and to.

#[cfg(test)]
mod examples;
mod places;

use super::{
  math::{self, Matrix},
  style::{
    OverviewCardStates, OverviewCards, OverviewLabelPosition,
    OverviewPose, OverviewStaggerOrder,
  },
};

/// How far the viewer sits from the screen, in screen widths: nearer bends
/// turned cards more.
const VIEW_DISTANCE: f32 = 1.3;

/// Vertical strips a bent card is drawn as, each flat and turned a little
/// more than the last.
pub(super) const STRIPS: usize = 12;

/// A rectangle in pixels: x, y, width and height.
pub(super) type Area = (f32, f32, f32, f32);

/// One card's place: its middle (`x`, `y`, `z`, in screen pixels, positive
/// `z` toward the viewer), its scale, turns in degrees (`roll` clockwise
/// in the screen's plane), its turn round the ring (`orbit`), how far it
/// is bent, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
  pub x: f32,
  pub y: f32,
  pub z: f32,
  pub scale: f32,
  pub roll: f32,
  pub rot_x: f32,
  pub rot_y: f32,

  /// Degrees about the upright axis through `Room::pivot`.
  pub orbit: f32,

  /// The arc the card's width is bent into, in degrees: positive brings
  /// its sides toward the viewer, as on a curved monitor; negative takes
  /// them away.
  pub bend: f32,

  pub opacity: f32,

  /// How far its content shows as the real screen does, from 0, fitted
  /// to the card, to 1: at full size, where its monitor shows it (only a
  /// scrolling workspace's strip differs).
  pub real: f32,
}

impl Pose {
  /// Flat at `center`, `scale` times its size.
  pub fn flat(center: (f32, f32), scale: f32) -> Self {
    Self {
      x: center.0,
      y: center.1,
      z: 0.0,
      scale,
      roll: 0.0,
      rot_x: 0.0,
      rot_y: 0.0,
      orbit: 0.0,
      bend: 0.0,
      opacity: 1.0,
      real: 0.0,
    }
  }

  /// Exactly over the area it shows, whose middle is `center`, its content
  /// as on the real screen.
  pub fn real(center: (f32, f32)) -> Self {
    Self {
      real: 1.0,
      ..Self::flat(center, 1.0)
    }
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

  /// Under each card, or over it, for its name.
  pub label: f32,

  /// Whether the name's room is over each card.
  pub label_above: bool,

  /// Times the size of every card.
  pub card_scale: f32,

  /// The radius of the ring `orbit` turns cards round, in pixels.
  pub ring_radius: f32,
}

impl Room {
  /// The room on a screen of `size` with working area `card`, laid out by
  /// `style` at `scale_factor`, keeping `top` clear (e.g. for a search
  /// box).
  pub fn new(
    size: (f32, f32),
    card: (f32, f32),
    style: &OverviewCards,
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
      label: px(label_height(style)),
      label_above: style.label_position == OverviewLabelPosition::Above,
      card_scale: style.clamped_card_scale(),
      ring_radius: style.layout.clamped_orbit_radius() * size.0,
    }
  }

  /// A card's scale at most `part` of the screen's width and height,
  /// times `card_scale`, and never past full size.
  pub fn fit(&self, part: (f32, f32)) -> f32 {
    let fit = (part.0 * self.size.0 / self.card.0)
      .min(part.1 * self.size.1 / self.card.1);
    (fit * self.card_scale).min(1.0)
  }

  pub fn center(&self) -> (f32, f32) {
    (self.size.0 / 2.0, self.size.1 / 2.0)
  }

  fn view_distance(&self) -> f32 {
    VIEW_DISTANCE * self.size.0
  }

  /// The point the ring of `orbit` turns about: behind the screen's middle
  /// by its radius, so the card in front sits on the screen.
  pub fn pivot(&self) -> [f32; 3] {
    [self.size.0 / 2.0, 0.0, -self.ring_radius]
  }
}

/// Room a card's name takes beside it, in logical pixels: its line and
/// the space between; none on the card.
pub(super) fn label_height(style: &OverviewCards) -> f32 {
  if style.show_labels && !style.label_position.is_inside() {
    style.clamped_label_size() * 2.0
  } else {
    0.0
  }
}

/// What a card is, for the states that move it.
// Each flag is a state of its own, any of which a card can be in at once.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CardState<'a> {
  /// Its workspace's name.
  pub name: &'a str,
  pub is_displayed: bool,
  pub is_empty: bool,

  /// Whether it holds a search's hit, while searching.
  pub hit: Option<bool>,
  pub is_hovered: bool,
  pub is_selected: bool,
}

/// `pose` moved by every state `card` is in, on `room`: its workspace's,
/// then displayed, empty, a search's hit or miss, hovered and selected,
/// each from where the last left it.
pub(super) fn stated(
  pose: Pose,
  states: &OverviewCardStates,
  card: &CardState,
  room: &Room,
) -> Pose {
  let by = [
    states.workspaces.get(card.name),
    card.is_displayed.then_some(&states.displayed),
    card.is_empty.then_some(&states.empty),
    card
      .hit
      .map(|is_hit| if is_hit { &states.hit } else { &states.miss }),
    card.is_hovered.then_some(&states.hovered),
    card.is_selected.then_some(&states.selected),
  ];
  by.into_iter()
    .flatten()
    .fold(pose, |pose, by| shifted(pose, by, room))
}

/// `pose` changed `by` a state, on `room`: positions in parts of the
/// screen and turns added, scale and opacity multiplied.
pub(super) fn shifted(pose: Pose, by: &OverviewPose, room: &Room) -> Pose {
  let of = |value: Option<f32>, neutral: f32| {
    value.filter(|value| value.is_finite()).unwrap_or(neutral)
  };
  Pose {
    x: pose.x + of(by.x, 0.0) * room.size.0,
    y: pose.y + of(by.y, 0.0) * room.size.1,
    z: pose.z + of(by.z, 0.0) * room.size.0,
    scale: pose.scale * of(by.scale, 1.0).clamp(0.0, 4.0),
    roll: pose.roll + of(by.roll, 0.0),
    rot_x: pose.rot_x + of(by.tilt, 0.0),
    rot_y: pose.rot_y + of(by.turn, 0.0),
    orbit: pose.orbit + of(by.orbit, 0.0),
    bend: (pose.bend + of(by.bend, 0.0)).clamp(-360.0, 360.0),
    opacity: (pose.opacity * of(by.opacity, 1.0)).clamp(0.0, 1.0),
    real: pose.real,
  }
}

/// How far apart two cards' middles may be, in pixels, and still start
/// together.
const STAGGER_TOLERANCE: f32 = 8.0;

/// Each card's place in the order cards start in, `order` going by their
/// middles on screen, `centers`, and the selected card's, `selected`;
/// cards without one start first. Cards in step (e.g. a grid's column,
/// going left to right) share a place.
pub(super) fn stagger_ranks(
  order: OverviewStaggerOrder,
  centers: &[Option<(f32, f32)>],
  selected: (f32, f32),
) -> Vec<usize> {
  #[allow(clippy::cast_possible_truncation)]
  let key = |index: usize, (x, y): (f32, f32)| -> i64 {
    let distance = (x - selected.0).hypot(y - selected.1);
    let value = match order {
      OverviewStaggerOrder::FromSelected => distance,
      OverviewStaggerOrder::ToSelected => -distance,
      OverviewStaggerOrder::LeftToRight => x,
      OverviewStaggerOrder::RightToLeft => -x,
      OverviewStaggerOrder::TopToBottom => y,
      OverviewStaggerOrder::BottomToTop => -y,
      OverviewStaggerOrder::Random => {
        // Knuth's multiplicative hash: shuffled, but the same each time.
        let hash = (index as u64).wrapping_mul(2_654_435_761) % 1009;
        return i64::try_from(hash).unwrap_or(0);
      }
    };
    (value / STAGGER_TOLERANCE).round() as i64
  };
  let keys = centers
    .iter()
    .enumerate()
    .map(|(index, center)| center.map(|center| key(index, center)))
    .collect::<Vec<_>>();
  let mut steps = keys.iter().flatten().copied().collect::<Vec<_>>();
  steps.sort_unstable();
  steps.dedup();
  keys
    .iter()
    .map(|key| {
      key
        .and_then(|key| steps.binary_search(&key).ok())
        .unwrap_or(0)
    })
    .collect()
}

/// How opaque a card is facing the viewer by `facing`, the cosine of its
/// turn away: none at `gone` and fully from `full`, smoothly between.
pub(super) fn facing_opacity(
  facing: f32,
  (gone, full): (f32, f32),
) -> f32 {
  let t = ((facing - gone) / (full - gone)).clamp(0.0, 1.0);
  t * t * (3.0 - 2.0 * t)
}

/// The cards' poses in a layout.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arranged {
  pub poses: Vec<Pose>,

  /// Cards per row, which the arrow keys move up and down by.
  pub columns: usize,
}

/// Each of `count` cards' pose in `style`'s layout on `room`, card
/// `front` in front if the layout follows the selection.
pub(super) fn arrange(
  style: &OverviewCards,
  room: &Room,
  count: usize,
  front: usize,
) -> Arranged {
  places::arrange(&style.layout, room, count, front)
}

/// The order to draw `poses` in, back first: furthest from the viewer
/// first, and of cards level with one another, those nearest card `front`
/// last.
pub(super) fn stacking(
  room: &Room,
  poses: &[Pose],
  front: usize,
) -> Vec<usize> {
  #[allow(clippy::cast_precision_loss)]
  let nearness = |index: usize| -(index as f32 - front as f32).abs();
  let mut order = (0..poses.len()).collect::<Vec<_>>();
  order.sort_by(|&a, &b| {
    depth(&poses[a], room)
      .total_cmp(&depth(&poses[b], room))
      .then(nearness(a).total_cmp(&nearness(b)))
  });
  order
}

/// How far toward the viewer a card's middle is, turned about the
/// ring's pivot with it.
fn depth(pose: &Pose, room: &Room) -> f32 {
  let m = math::about(room.pivot(), &math::rotate_y(pose.orbit));
  pose.x * m[0][2] + pose.y * m[1][2] + pose.z * m[2][2] + m[3][2]
}

/// Where composition draws a card in `pose` on `room`: the product the
/// card's expression builds, in the same order.
pub(super) fn card_matrix(pose: &Pose, room: &Room) -> Matrix {
  let (width, height) = room.card;
  let steps = [
    math::translate(-width / 2.0, -height / 2.0, 0.0),
    math::scale(pose.scale, pose.scale, 1.0),
    math::rotate_z(pose.roll),
    math::rotate_x(pose.rot_x),
    math::rotate_y(pose.rot_y),
    math::translate(pose.x, pose.y, pose.z),
    math::about(room.pivot(), &math::rotate_y(pose.orbit)),
    view_matrix(room),
  ];
  steps
    .iter()
    .fold(math::IDENTITY, |done, step| math::mul(&done, step))
}

/// Where point (`x`, `y`) of a card in `pose`, in its own pixels, is on
/// screen, bent with it; `None` behind the viewer.
pub(super) fn card_point(
  pose: &Pose,
  room: &Room,
  (x, y): (f32, f32),
) -> Option<(f32, f32)> {
  let width = room.card.0;
  let (_, along, toward) = strip_on_arc(pose.bend, width, x - width / 2.0);
  math::project(&card_matrix(pose, room), [width / 2.0 + along, y, toward])
}

/// A card's corners on screen, clockwise from its top left; `None` if any
/// is behind the viewer. A bent card's are its ends'.
pub(super) fn corners(
  pose: &Pose,
  room: &Room,
) -> Option<[(f32, f32); 4]> {
  let (width, height) = room.card;
  Some([
    card_point(pose, room, (0.0, 0.0))?,
    card_point(pose, room, (width, 0.0))?,
    card_point(pose, room, (width, height))?,
    card_point(pose, room, (0.0, height))?,
  ])
}

/// Strip `index` of a bent card's `STRIPS` on screen, as drawn, clockwise
/// from its top left, and its left edge in the card's pixels; `None` if
/// any corner is behind the viewer.
pub(super) fn strip_corners(
  pose: &Pose,
  room: &Room,
  index: usize,
) -> Option<([(f32, f32); 4], f32)> {
  let height = room.card.1;
  let strip = strip_width(room);
  let m =
    math::mul(&strip_place(pose, room, index), &card_matrix(pose, room));
  #[allow(clippy::cast_precision_loss)]
  let left = index as f32 * strip;
  Some((
    [
      math::project(&m, [0.0, 0.0, 0.0])?,
      math::project(&m, [strip, 0.0, 0.0])?,
      math::project(&m, [strip, height, 0.0])?,
      math::project(&m, [0.0, height, 0.0])?,
    ],
    left,
  ))
}

/// The box round the cards seen in `poses` as drawn on `room`, their
/// names' room included, grown by `padding` all round and `header` more
/// on top, within the screen; `None` if no card is seen.
pub(super) fn panel_area(
  poses: &[Pose],
  room: &Room,
  padding: f32,
  header: f32,
) -> Option<Area> {
  let mut bounds: Option<[f32; 4]> = None;
  for pose in poses.iter().filter(|pose| pose.opacity > 0.01) {
    let Some(corners) = corners(pose, room) else {
      continue;
    };
    for (x, y) in corners {
      let [left, top, right, bottom] = bounds.get_or_insert([x, y, x, y]);
      *left = left.min(x);
      *top = top.min(y);
      *right = right.max(x);
      *bottom = bottom.max(y);
    }
  }
  let [left, top, right, bottom] = bounds?;
  let (top, bottom) = if room.label_above {
    (top - room.label, bottom)
  } else {
    (top, bottom + room.label)
  };
  let left = (left - padding).max(0.0);
  let top = (top - padding - header).max(0.0);
  let right = (right + padding).min(room.size.0);
  let bottom = (bottom + padding).min(room.size.1);
  (right > left && bottom > top).then_some((
    left,
    top,
    right - left,
    bottom - top,
  ))
}

/// Width of each of a bent card's strips, in its own pixels.
#[allow(clippy::cast_precision_loss)]
pub(super) fn strip_width(room: &Room) -> f32 {
  room.card.0 / STRIPS as f32
}

/// Where the point of a card `width` wide `x` from its middle goes when
/// the card is bent into an arc of `bend` degrees: its turn about the
/// vertical, in degrees, and its new `x` and `z`, both from the card's
/// middle.
pub(super) fn strip_on_arc(
  bend: f32,
  width: f32,
  x: f32,
) -> (f32, f32, f32) {
  let angle = bend.to_radians() * x / width.max(1.0);
  if angle.abs() < 1e-5 {
    return (0.0, x, 0.0);
  }
  (
    -angle.to_degrees(),
    x * angle.sin() / angle,
    x * (1.0 - angle.cos()) / angle,
  )
}

/// Where strip `index` of a bent card in `pose` on `room` is drawn, from
/// its own pixels to the card's: shrunk to the chord between its ends on
/// the arc, turned onto it. Mirrors `motion::STRIP_PLACE`.
pub(super) fn strip_place(
  pose: &Pose,
  room: &Room,
  index: usize,
) -> Matrix {
  let width = room.card.0;
  #[allow(clippy::cast_precision_loss)]
  let (count, k) =
    (STRIPS as f32, (index as f32 + 0.5) / STRIPS as f32 - 0.5);
  let arc = pose.bend.to_radians();
  let half = arc / (2.0 * count);
  let (ratio, along, toward) = if arc.abs() < 1e-5 {
    (1.0, width * k, 0.0)
  } else {
    (
      half.sin() / half,
      width * half.cos() * (arc * k).sin() / arc,
      width * (1.0 - half.cos() * (arc * k).cos()) / arc,
    )
  };
  let steps = [
    math::translate(-strip_width(room) / 2.0, 0.0, 0.0),
    math::scale(ratio, 1.0, 1.0),
    math::rotate_y(-(arc * k).to_degrees()),
    math::translate(width / 2.0 + along, 0.0, toward),
  ];
  steps
    .iter()
    .fold(math::IDENTITY, |done, step| math::mul(&done, step))
}

/// The perspective every card is seen in, from in front of the screen's
/// middle.
pub(super) fn view_matrix(room: &Room) -> Matrix {
  let (center_x, center_y) = room.center();
  math::perspective(center_x, center_y, room.view_distance())
}

#[cfg(test)]
pub(super) mod tests {
  use super::{
    corners, panel_area, shifted, stacking, stagger_ranks, stated,
    strip_on_arc, strip_place, strip_width, CardState, Pose, Room, STRIPS,
  };
  use crate::overview::style::{
    OverviewCardStates, OverviewPose, OverviewStaggerOrder,
  };

  pub const ROOM: Room = Room {
    size: (2560.0, 1440.0),
    card: (2560.0, 1392.0),
    area: [64.0, 64.0, 2432.0, 1312.0],
    label: 30.0,
    label_above: false,
    card_scale: 1.0,
    ring_radius: 0.42 * 2560.0,
  };

  #[test]
  fn staggers_go_by_place_on_screen_and_share_a_step_in_line() {
    let centers = [
      Some((100.0, 100.0)),
      Some((500.0, 100.0)),
      Some((100.0, 400.0)),
      None,
      Some((903.0, 100.0)),
    ];
    let selected = (500.0, 100.0);
    assert_eq!(
      stagger_ranks(OverviewStaggerOrder::LeftToRight, &centers, selected),
      [0, 1, 0, 0, 2]
    );
    assert_eq!(
      stagger_ranks(OverviewStaggerOrder::TopToBottom, &centers, selected),
      [0, 0, 1, 0, 0]
    );
    assert_eq!(
      stagger_ranks(
        OverviewStaggerOrder::FromSelected,
        &centers,
        selected
      ),
      [1, 0, 2, 0, 1]
    );
    assert_eq!(
      stagger_ranks(OverviewStaggerOrder::ToSelected, &centers, selected),
      [1, 2, 0, 0, 1]
    );
    let random =
      stagger_ranks(OverviewStaggerOrder::Random, &centers, selected);
    assert_eq!(
      random,
      stagger_ranks(OverviewStaggerOrder::Random, &centers, selected)
    );
    let mut seen = [random[0], random[1], random[2], random[4]];
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2, 3]);
  }

  #[test]
  fn a_real_pose_covers_its_area_exactly() {
    let pose = Pose::real((1280.0, 696.0));
    let quad = corners(&pose, &ROOM).expect("in front");
    let expected =
      [(0.0, 0.0), (2560.0, 0.0), (2560.0, 1392.0), (0.0, 1392.0)];
    for (got, want) in quad.iter().zip(expected) {
      assert!(
        (got.0 - want.0).abs() < 0.01 && (got.1 - want.1).abs() < 0.01,
        "{got:?} != {want:?}"
      );
    }
  }

  /// Whether `quad` lies within the screen, give or take a pixel.
  pub fn on_screen(quad: &[(f32, f32); 4]) -> bool {
    quad.iter().all(|&(x, y)| {
      (-1.0..=ROOM.size.0 + 1.0).contains(&x)
        && (-1.0..=ROOM.size.1 + 1.0).contains(&y)
    })
  }

  #[test]
  fn a_bent_strip_follows_the_arc() {
    let (angle, x, z) = strip_on_arc(60.0, 600.0, 300.0);
    let radius = 600.0 / 60f32.to_radians();
    assert!((angle + 30.0).abs() < 1e-3);
    assert!((x - radius * 0.5).abs() < 1e-2);
    assert!(z > 0.0, "sides come toward the viewer");
    assert_eq!(strip_on_arc(0.0, 600.0, 120.0), (0.0, 120.0, 0.0));
    let (_, _, away) = strip_on_arc(-60.0, 600.0, 300.0);
    assert!(away < 0.0);
  }

  #[test]
  fn a_card_turned_about_the_pivot_moves_aside_and_back() {
    let card = Pose::flat(ROOM.center(), 0.3);
    let front = corners(&card, &ROOM).expect("in front");
    let side = Pose {
      orbit: 60.0,
      ..card
    };
    let quad = corners(&side, &ROOM).expect("in front");
    assert!(quad[0].0 > front[0].0, "moves right");
    for (top, bottom) in [(0, 3), (1, 2)] {
      let height = |q: &[(f32, f32); 4]| q[bottom].1 - q[top].1;
      assert!(height(&quad) < height(&front), "goes back");
    }
  }

  #[test]
  fn a_state_moves_turns_and_scales_a_pose() {
    let pose = Pose {
      opacity: 0.8,
      ..Pose::flat(ROOM.center(), 0.4)
    };
    let by = OverviewPose {
      y: Some(-0.1),
      turn: Some(-80.0),
      scale: Some(1.5),
      opacity: Some(0.5),
      ..OverviewPose::default()
    };
    let moved = shifted(pose, &by, &ROOM);
    assert!((moved.y - (pose.y - 0.1 * ROOM.size.1)).abs() < 1e-3);
    assert!((moved.rot_y + 80.0).abs() < 1e-3);
    assert!((moved.scale - 0.6).abs() < 1e-5);
    assert!((moved.opacity - 0.4).abs() < 1e-5);
    assert_eq!(shifted(pose, &OverviewPose::default(), &ROOM), pose);
  }

  #[test]
  fn a_card_takes_every_state_it_is_in_in_order() {
    let lift = |y: f32| OverviewPose {
      y: Some(y),
      ..OverviewPose::default()
    };
    let states = OverviewCardStates {
      workspaces: [("9".to_string(), lift(-0.1))].into(),
      displayed: lift(-0.01),
      empty: OverviewPose {
        opacity: Some(0.5),
        ..OverviewPose::default()
      },
      hit: lift(-0.02),
      miss: lift(0.3),
      hovered: lift(-0.03),
      selected: OverviewPose {
        scale: Some(2.0),
        ..OverviewPose::default()
      },
    };
    let pose = Pose::flat(ROOM.center(), 0.3);
    let y = |card: &CardState| {
      (stated(pose, &states, card, &ROOM).y - pose.y) / ROOM.size.1
    };
    assert!(y(&CardState::default()).abs() < 1e-5);
    let all = CardState {
      name: "9",
      is_displayed: true,
      is_empty: true,
      hit: Some(true),
      is_hovered: true,
      is_selected: true,
    };
    assert!((y(&all) + 0.16).abs() < 1e-5);
    let moved = stated(pose, &states, &all, &ROOM);
    assert!((moved.scale - 0.6).abs() < 1e-5);
    assert!((moved.opacity - 0.5).abs() < 1e-5);
    let missed = CardState {
      hit: Some(false),
      ..CardState::default()
    };
    assert!((y(&missed) - 0.3).abs() < 1e-5);
    let elsewhere = CardState {
      name: "8",
      ..CardState::default()
    };
    assert!(y(&elsewhere).abs() < 1e-5);
    assert!(states.moves());
    assert!(!OverviewCardStates::default().moves());
  }

  #[test]
  fn card_scale_grows_cards_up_to_full_size() {
    let part = (0.3, 0.3);
    let base = ROOM.fit(part);
    let larger = Room {
      card_scale: 1.5,
      ..ROOM
    };
    assert!((larger.fit(part) - 1.5 * base).abs() < 1e-4);
    let huge = Room {
      card_scale: 2.0,
      ..ROOM
    };
    assert!((huge.fit((0.9, 0.9)) - 1.0).abs() < f32::EPSILON);
  }

  #[test]
  fn cards_draw_nearest_the_viewer_last() {
    let at = |z: f32, orbit: f32| Pose {
      z,
      orbit,
      ..Pose::flat(ROOM.center(), 0.3)
    };
    // In front, behind, and turned round the back of the ring.
    let poses = [at(0.0, 0.0), at(-500.0, 0.0), at(0.0, 180.0)];
    assert_eq!(stacking(&ROOM, &poses, 0), [2, 1, 0]);
    // Level with one another, the front card goes last.
    let level = [at(0.0, 0.0); 3];
    assert_eq!(stacking(&ROOM, &level, 1).last(), Some(&1));
  }

  #[test]
  fn strips_meet_edge_to_edge_on_the_arc() {
    let pose = Pose {
      bend: 70.0,
      ..Pose::flat(ROOM.center(), 0.4)
    };
    let strip = strip_width(&ROOM);
    for index in 0..STRIPS {
      let m = strip_place(&pose, &ROOM, index);
      #[allow(clippy::cast_precision_loss)]
      let left = index as f32 * strip;
      for (x, edge) in [(0.0, left), (strip, left + strip)] {
        // Where the strip's edge lands, in the card's own space.
        let p = [
          x * m[0][0] + m[3][0],
          x * m[0][1] + m[3][1],
          x * m[0][2] + m[3][2],
        ];
        let width = ROOM.card.0;
        let (_, along, toward) =
          strip_on_arc(pose.bend, width, edge - width / 2.0);
        assert!(
          (p[0] - (width / 2.0 + along)).abs() < 0.05,
          "{index} {p:?}"
        );
        assert!((p[2] - toward).abs() < 0.05, "{index} {p:?}");
      }
    }
    // Flat, they lie in the card's plane, side by side.
    let flat = strip_place(&Pose::flat(ROOM.center(), 0.4), &ROOM, 3);
    assert!((flat[3][0] - 3.0 * strip).abs() < 1e-3);
  }

  #[test]
  fn the_panel_wraps_seen_cards_and_their_names_within_the_screen() {
    let scale = 0.25;
    let (width, height) = (ROOM.card.0 * scale, ROOM.card.1 * scale);
    let left = Pose::flat((800.0, 700.0), scale);
    let right = Pose::flat((1600.0, 700.0), scale);
    let hidden = Pose {
      opacity: 0.0,
      ..Pose::flat((100.0, 100.0), scale)
    };
    let area = panel_area(&[left, right, hidden], &ROOM, 20.0, 32.0);
    let Some((x, y, w, h)) = area else {
      panic!("no panel");
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(near(x, 800.0 - width / 2.0 - 20.0), "{x}");
    assert!(near(y, 700.0 - height / 2.0 - 52.0), "{y}");
    assert!(near(w, 800.0 + width + 40.0), "{w}");
    assert!(near(h, height + ROOM.label + 72.0), "{h}");

    let edge = Pose::flat((60.0, 60.0), scale);
    let Some((x, y, ..)) = panel_area(&[edge], &ROOM, 20.0, 0.0) else {
      panic!("no panel");
    };
    assert!(x.abs() < f32::EPSILON && y.abs() < f32::EPSILON);
    assert_eq!(panel_area(&[hidden], &ROOM, 20.0, 0.0), None);
  }
}
