//! What keys and the mouse do in the overview, and which card or window
//! they land on, kept free of drawing so it can be tested.

use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_0, VK_9, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
  VK_RIGHT, VK_UP,
};

use super::{
  layout::{corners, strip_corners, strip_width, Pose, Room, STRIPS},
  math,
};
use crate::OverviewWorkspace;

/// What the user asked of the overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
  /// Close without a pick, giving focus back to the window that had it.
  Cancel,

  /// Select the card beside the selected one.
  Move(Direction),

  /// Select the card this many after the selected one (before it, if
  /// negative), as the wheel does.
  Step(i32),

  /// Go to what is selected.
  Pick,

  /// Go to the workspace of a digit key, 0 being the tenth.
  Digit(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
  Left,
  Right,
  Up,
  Down,
}

/// What pressing `key` asks for, if anything, with `Alt` held if `alt`.
pub(super) fn key_intent(key: VIRTUAL_KEY, alt: bool) -> Option<Intent> {
  let intent = match key {
    VK_ESCAPE => Intent::Cancel,
    VK_RETURN => Intent::Pick,
    VK_LEFT => Intent::Move(Direction::Left),
    VK_RIGHT => Intent::Move(Direction::Right),
    VK_UP => Intent::Move(Direction::Up),
    VK_DOWN => Intent::Move(Direction::Down),
    // Typed digits are for the search; `Alt` makes them commands, as the
    // sample config's workspace keybindings.
    _ if alt && (VK_0.0..=VK_9.0).contains(&key.0) => {
      Intent::Digit(u8::try_from(key.0 - VK_0.0).ok()?)
    }
    _ => return None,
  };
  Some(intent)
}

/// The card `direction` of card `index` among `count`, laid out in rows of
/// `columns`; `index` itself at an edge.
pub(super) fn step_in_grid(
  index: usize,
  count: usize,
  columns: usize,
  direction: Direction,
) -> usize {
  let columns = columns.max(1);
  let last = count.saturating_sub(1);
  match direction {
    Direction::Left => index.saturating_sub(1),
    Direction::Right => (index + 1).min(last),
    Direction::Up => index.checked_sub(columns).unwrap_or(index),
    // Onto the last card from a column the short last row lacks.
    Direction::Down if index / columns < last / columns => {
      (index + columns).min(last)
    }
    Direction::Down => index,
  }
}

/// Card `index` stepped `by` among `count`, kept within them.
pub(super) fn step_by(index: usize, count: usize, by: i32) -> usize {
  let last = count.saturating_sub(1);
  let magnitude = usize::try_from(by.unsigned_abs()).unwrap_or(usize::MAX);
  if by < 0 {
    index.saturating_sub(magnitude)
  } else {
    index.saturating_add(magnitude).min(last)
  }
}

/// Name of the workspace digit `digit` stands for, 0 being the tenth: the
/// one named after it when workspaces are numbered, whether it has a card
/// or is one of `others`, else the one at its place among `workspaces`
/// (not counting the special workspace).
pub(super) fn digit_workspace(
  digit: u8,
  workspaces: &[OverviewWorkspace],
  others: &[String],
) -> Option<String> {
  let number = if digit == 0 { 10 } else { usize::from(digit) };
  let is_numbered = !others.is_empty()
    || workspaces
      .iter()
      .any(|workspace| workspace.name.parse::<usize>().is_ok());

  if !is_numbered {
    return workspaces
      .iter()
      .filter(|workspace| !workspace.is_special)
      .nth(number - 1)
      .map(|workspace| workspace.name.clone());
  }

  workspaces
    .iter()
    .map(|workspace| &workspace.name)
    .chain(others)
    .find(|name| name.parse::<usize>() == Ok(number))
    .cloned()
}

/// How far a card at `pose` in `room` leans toward `point`, at most `lean`
/// degrees: (about x, about y), the side nearer the point pressed away.
pub(super) fn lean_toward(
  pose: &Pose,
  room: &Room,
  point: (f32, f32),
  lean: f32,
) -> (f32, f32) {
  let half = (
    (room.card.0 * pose.scale / 2.0).max(1.0),
    (room.card.1 * pose.scale / 2.0).max(1.0),
  );
  let across = ((point.0 - pose.x) / half.0).clamp(-1.0, 1.0);
  let down = ((point.1 - pose.y) / half.1).clamp(-1.0, 1.0);
  (-down * lean, across * lean)
}

/// Where `point` on the screen lands on the card in `pose`, in the card's
/// own pixels from its top-left; `None` off the card.
///
/// Flat and turned cards are inverted exactly; bent ones strip by strip,
/// as they are drawn.
pub(super) fn point_on_card(
  pose: &Pose,
  room: &Room,
  point: (f32, f32),
) -> Option<(f32, f32)> {
  if pose.bend.abs() < 1e-3 {
    let quad = corners(pose, room)?;
    if !math::contains(&quad, point) {
      return None;
    }
    let (u, v) = unit_point_in_quad(&quad, point);
    return Some((u * room.card.0, v * room.card.1));
  }

  let strip = strip_width(room);
  (0..STRIPS).find_map(|index| {
    let (quad, left) = strip_corners(pose, room, index)?;
    if !math::contains(&quad, point) {
      return None;
    }
    let (u, v) = unit_point_in_quad(&quad, point);
    Some((left + u * strip, v * room.card.1))
  })
}

/// (`u`, `v`) from 0 to 1 across and down `quad` (clockwise from its top
/// left) at `point`. A flat card, or strip, is seen through a perspective
/// that maps the unit square onto its quad as a homography, so inverting
/// that is exact.
fn unit_point_in_quad(
  quad: &[(f32, f32); 4],
  point: (f32, f32),
) -> (f32, f32) {
  let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] =
    quad.map(|(x, y)| (f64::from(x), f64::from(y)));

  // The homography taking (0, 0), (1, 0), (1, 1), (0, 1) to the corners
  // (Heckbert's square-to-quad), as rows of `[x, y, w] = [u, v, 1] * m`.
  let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
  let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
  let det = dx1 * dy2 - dx2 * dy1;
  let (along, down) = if det.abs() < 1e-12 {
    (0.0, 0.0)
  } else {
    ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det)
  };
  let m = [
    [x1 - x0 + along * x1, y1 - y0 + along * y1, along],
    [x3 - x0 + down * x3, y3 - y0 + down * y3, down],
    [x0, y0, 1.0],
  ];

  // `[u, v, 1]` is `[x, y, 1]` times `m`'s inverse, up to scale: its
  // adjugate does.
  let cofactor = |r0: usize, r1: usize, c0: usize, c1: usize| {
    m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
  };
  let adjugate = [
    [
      cofactor(1, 2, 1, 2),
      -cofactor(0, 2, 1, 2),
      cofactor(0, 1, 1, 2),
    ],
    [
      -cofactor(1, 2, 0, 2),
      cofactor(0, 2, 0, 2),
      -cofactor(0, 1, 0, 2),
    ],
    [
      cofactor(1, 2, 0, 1),
      -cofactor(0, 2, 0, 1),
      cofactor(0, 1, 0, 1),
    ],
  ];
  let (px, py) = (f64::from(point.0), f64::from(point.1));
  let column =
    |c: usize| px * adjugate[0][c] + py * adjugate[1][c] + adjugate[2][c];
  let w = column(2);
  if w.abs() < 1e-12 {
    return (0.5, 0.5);
  }
  #[allow(clippy::cast_possible_truncation)]
  let (u, v) = ((column(0) / w) as f32, (column(1) / w) as f32);
  (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

/// The top-most card at `point` among `poses`, drawn in `order`, back
/// first.
pub(super) fn card_at(
  poses: &[Pose],
  order: &[usize],
  room: &Room,
  point: (f32, f32),
) -> Option<usize> {
  order.iter().rev().copied().find(|&index| {
    poses.get(index).is_some_and(|pose| {
      pose.opacity > 0.05 && point_on_card(pose, room, point).is_some()
    })
  })
}

#[cfg(test)]
mod tests {
  use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_3, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_W,
  };

  use super::{
    card_at, digit_workspace, key_intent, lean_toward, point_on_card,
    step_by, step_in_grid, Direction, Intent,
  };
  use crate::{
    overview::{
      layout::{card_matrix, card_point, tests::ROOM, Pose},
      math,
    },
    OverviewWorkspace,
  };

  #[test]
  fn keys_map_to_intents() {
    assert_eq!(key_intent(VK_ESCAPE, false), Some(Intent::Cancel));
    assert_eq!(key_intent(VK_RETURN, false), Some(Intent::Pick));
    assert_eq!(
      key_intent(VK_LEFT, false),
      Some(Intent::Move(Direction::Left))
    );
    assert_eq!(key_intent(VK_3, true), Some(Intent::Digit(3)));
    assert_eq!(key_intent(VK_3, false), None);
    assert_eq!(key_intent(VK_W, false), None);
  }

  #[test]
  fn arrows_move_through_the_grid_and_stop_at_its_edges() {
    // 7 cards in rows of 3: 0 1 2 / 3 4 5 / 6.
    assert_eq!(step_in_grid(0, 7, 3, Direction::Left), 0);
    assert_eq!(step_in_grid(1, 7, 3, Direction::Right), 2);
    assert_eq!(step_in_grid(6, 7, 3, Direction::Right), 6);
    assert_eq!(step_in_grid(4, 7, 3, Direction::Up), 1);
    assert_eq!(step_in_grid(1, 7, 3, Direction::Up), 1);
    assert_eq!(step_in_grid(1, 7, 3, Direction::Down), 4);
    assert_eq!(step_in_grid(5, 7, 3, Direction::Down), 6);
    assert_eq!(step_in_grid(6, 7, 3, Direction::Down), 6);
  }

  #[test]
  fn steps_stay_within_the_cards() {
    assert_eq!(step_by(0, 4, -1), 0);
    assert_eq!(step_by(2, 4, 1), 3);
    assert_eq!(step_by(3, 4, 5), 3);
  }

  #[test]
  fn digits_go_by_name_when_numbered_else_by_place() {
    let named = |names: &[&str]| {
      names
        .iter()
        .map(|name| OverviewWorkspace {
          name: (*name).to_string(),
          ..OverviewWorkspace::default()
        })
        .collect::<Vec<_>>()
    };
    let numbered = named(&["2", "1"]);
    assert_eq!(digit_workspace(1, &numbered, &[]), Some("1".into()));
    assert_eq!(
      digit_workspace(0, &numbered, &["10".into()]),
      Some("10".into())
    );
    let words = named(&["web", "code"]);
    assert_eq!(digit_workspace(2, &words, &[]), Some("code".into()));
    assert_eq!(digit_workspace(3, &words, &[]), None);
  }

  #[test]
  fn cards_lean_toward_the_cursor() {
    let pose = Pose::flat((800.0, 500.0), 0.25);
    let (about_x, about_y) = lean_toward(&pose, &ROOM, (2000.0, 0.0), 6.0);
    // Right and above: the right edge and the top pressed away.
    assert!((about_y - 6.0).abs() < 1e-4);
    assert!((about_x - 6.0).abs() < 1e-4);
    assert_eq!(lean_toward(&pose, &ROOM, (800.0, 500.0), 6.0), (0.0, 0.0));
  }
  #[test]
  fn points_map_back_onto_flat_and_turned_cards() {
    let flat = Pose::flat((800.0, 500.0), 0.25);
    // The card's middle is the pose's middle.
    let middle =
      point_on_card(&flat, &ROOM, (800.0, 500.0)).expect("on the card");
    assert!((middle.0 - 1280.0).abs() < 0.5);
    assert!((middle.1 - 696.0).abs() < 0.5);
    assert_eq!(point_on_card(&flat, &ROOM, (100.0, 100.0)), None);

    let turned = Pose {
      roll: 8.0,
      rot_y: 12.0,
      rot_x: -6.0,
      ..flat
    };
    // A point of the card drawn where the matrix puts it maps back to it.
    let m = card_matrix(&turned, &ROOM);
    let drawn = math::project(&m, [640.0, 348.0, 0.0]).expect("in front");
    let back = point_on_card(&turned, &ROOM, drawn).expect("on the card");
    assert!((back.0 - 640.0).abs() < 0.5, "{back:?}");
    assert!((back.1 - 348.0).abs() < 0.5, "{back:?}");
  }

  #[test]
  fn points_map_back_onto_bent_cards() {
    let bent = Pose {
      bend: 40.0,
      rot_y: 10.0,
      ..Pose::flat((1280.0, 700.0), 0.3)
    };
    for on_card in [(300.0, 200.0), (1280.0, 696.0), (2400.0, 1300.0)] {
      let drawn = card_point(&bent, &ROOM, on_card).expect("in front");
      let back = point_on_card(&bent, &ROOM, drawn).expect("on the card");
      assert!((back.0 - on_card.0).abs() < 4.0, "{back:?} {on_card:?}");
      assert!((back.1 - on_card.1).abs() < 4.0, "{back:?} {on_card:?}");
    }
    assert_eq!(point_on_card(&bent, &ROOM, (5.0, 5.0)), None);
  }

  #[test]
  fn the_top_most_visible_card_is_hit() {
    let under = Pose::flat((800.0, 500.0), 0.25);
    let over = Pose::flat((850.0, 520.0), 0.25);
    let hidden = Pose {
      opacity: 0.0,
      ..Pose::flat((850.0, 520.0), 0.3)
    };
    let order = [0, 1];
    let at = |poses: &[Pose], point| card_at(poses, &order, &ROOM, point);
    assert_eq!(at(&[under, over], (820.0, 510.0)), Some(1));
    assert_eq!(at(&[under, hidden], (820.0, 510.0)), Some(0));
    assert_eq!(at(&[under, over], (10.0, 10.0)), None);
    // Drawn the other way round, the first is on top.
    assert_eq!(
      card_at(&[under, over], &[1, 0], &ROOM, (820.0, 510.0)),
      Some(0)
    );
  }
}
