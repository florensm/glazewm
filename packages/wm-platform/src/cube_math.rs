//! Where a workspace cube's two faces are as it turns, in composition's
//! row-vector form (`point * M`): the outgoing workspace on the front
//! face, the incoming one on the side it turns in from.

/// A 4x4 matrix multiplying row vectors.
pub type Matrix = [[f32; 4]; 4];

/// Which way a cube turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeAxis {
  /// About its upright middle: the incoming face comes in from a side.
  Horizontal,
  /// About its level middle: the incoming face comes in from above or
  /// below.
  Vertical,
}

/// How a cube turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubeTurn {
  pub axis: CubeAxis,

  /// Whether the incoming face comes from the right (or below), rather
  /// than the left (or above).
  pub is_forward: bool,

  /// How far it draws back mid-turn past what keeps its nearest edge on
  /// the screen, in its side's lengths.
  pub depth: f32,
}

/// How far the viewer sits from the screen, in the cube's side lengths:
/// nearer bends it more.
const VIEW_DISTANCE: f32 = 2.0;

/// How dark a face turns as it faces away, at edge-on.
const SHADE: f32 = 0.6;

/// The outgoing and incoming faces' matrices `progress` of the way
/// through `turn` (0 the outgoing face flat, 1 the incoming one), for
/// faces `size` large. A spring's overshoot turns it past either end.
#[must_use]
pub fn face_matrices(
  turn: CubeTurn,
  progress: f32,
  (width, height): (f32, f32),
) -> [Matrix; 2] {
  let side = match turn.axis {
    CubeAxis::Horizontal => width,
    CubeAxis::Vertical => height,
  }
  .max(1.0);
  let sign = if turn.is_forward { 1.0 } else { -1.0 };
  let angle = (progress * 90.0 * sign).to_radians();
  let quarter = (90.0 * sign).to_radians();

  // About the cube's middle, half a side behind the screen.
  let (pivot_x, pivot_y) = match turn.axis {
    CubeAxis::Horizontal => (width / 2.0, 0.0),
    CubeAxis::Vertical => (0.0, height / 2.0),
  };
  let to_pivot = translate(-pivot_x, -pivot_y, side / 2.0);
  let from_pivot = translate(pivot_x, pivot_y, -side / 2.0);
  let rotate = |radians: f32| match turn.axis {
    CubeAxis::Horizontal => rotate_y(radians),
    CubeAxis::Vertical => rotate_x(radians),
  };

  // Turned by θ, its nearest edge is `(sin θ + cos θ - 1) / 2` of a side
  // in front of the screen: drawn back that far, it never grows past it.
  let turned = (progress * 90.0).to_radians();
  let forward =
    (side / 2.0 * (turned.sin() + turned.cos() - 1.0)).max(0.0);
  let reach = (progress.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
  let pull =
    translate(0.0, 0.0, -(forward + turn.depth.max(0.0) * side * reach));
  let (center_x, center_y) = (width / 2.0, height / 2.0);
  let view = mul(
    &mul(
      &translate(-center_x, -center_y, 0.0),
      &perspective(side * VIEW_DISTANCE),
    ),
    &translate(center_x, center_y, 0.0),
  );

  let face = |radians: f32| {
    let turned = mul(&mul(&to_pivot, &rotate(radians)), &from_pivot);
    mul(&mul(&turned, &pull), &view)
  };
  [face(angle), face(angle - quarter)]
}

/// How dark the outgoing and incoming faces are `progress` of the way, as
/// they face away from the viewer, from 0 to `SHADE`.
#[must_use]
pub fn face_shades(progress: f32) -> [f32; 2] {
  let turned = |part: f32| {
    let radians = (part.clamp(0.0, 1.0) * 90.0).to_radians();
    SHADE * (1.0 - radians.cos())
  };
  [turned(progress), turned(1.0 - progress)]
}

/// `a` then `b`, for row vectors.
fn mul(a: &Matrix, b: &Matrix) -> Matrix {
  let mut out = [[0.0; 4]; 4];
  for (i, row) in out.iter_mut().enumerate() {
    for (j, cell) in row.iter_mut().enumerate() {
      *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
    }
  }
  out
}

fn translate(x: f32, y: f32, z: f32) -> Matrix {
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [x, y, z, 1.0],
  ]
}

/// About the Y axis: a positive angle brings the right face to the front.
fn rotate_y(radians: f32) -> Matrix {
  let (sin, cos) = radians.sin_cos();
  [
    [cos, 0.0, sin, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [-sin, 0.0, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// About the X axis: a positive angle brings the bottom face to the
/// front.
fn rotate_x(radians: f32) -> Matrix {
  let (sin, cos) = radians.sin_cos();
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, cos, sin, 0.0],
    [0.0, -sin, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// Seen from `distance` in front: what comes toward the viewer (positive
/// z) grows, what goes away shrinks.
fn perspective(distance: f32) -> Matrix {
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, -1.0 / distance.max(1.0)],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

#[cfg(test)]
mod tests {
  use super::*;

  const SIZE: (f32, f32) = (1600.0, 900.0);

  fn turn(axis: CubeAxis, is_forward: bool) -> CubeTurn {
    CubeTurn {
      axis,
      is_forward,
      depth: 0.0,
    }
  }

  /// Where `point` of a face is drawn by `matrix`, and how far forward of
  /// the screen it is before the view.
  fn project(matrix: &Matrix, (px, py): (f32, f32)) -> (f32, f32) {
    let row = [px, py, 0.0, 1.0];
    let column =
      |j: usize| (0..4).map(|k| row[k] * matrix[k][j]).sum::<f32>();
    (column(0) / column(3), column(1) / column(3))
  }

  fn near((ax, ay): (f32, f32), (bx, by): (f32, f32)) -> bool {
    (ax - bx).abs() < 0.05 && (ay - by).abs() < 0.05
  }

  #[test]
  fn each_end_shows_one_face_flat_and_the_other_edge_on() {
    for axis in [CubeAxis::Horizontal, CubeAxis::Vertical] {
      let turn = turn(axis, true);
      let [out, incoming] = face_matrices(turn, 0.0, SIZE);
      for corner in [(0.0, 0.0), SIZE, (SIZE.0, 0.0)] {
        assert!(near(project(&out, corner), corner), "{axis:?}");
      }
      let [out, incoming_end] = face_matrices(turn, 1.0, SIZE);
      for corner in [(0.0, 0.0), SIZE] {
        assert!(near(project(&incoming_end, corner), corner), "{axis:?}");
      }

      // Edge-on: its near edge on the screen's, its far one behind it.
      let near_edge = |matrix: &Matrix, point| project(matrix, point);
      match axis {
        CubeAxis::Horizontal => {
          // Coming in from the right, gone out to the left.
          assert!(
            (near_edge(&incoming, (0.0, 0.0)).0 - SIZE.0).abs() < 0.05
          );
          assert!(near_edge(&incoming, (SIZE.0, 0.0)).0 < SIZE.0 - 1.0);
          assert!(near_edge(&out, (SIZE.0, 0.0)).0.abs() < 0.05);
          assert!(near_edge(&out, (0.0, 0.0)).0 > 1.0);
        }
        CubeAxis::Vertical => {
          // Coming in from below, gone out above.
          assert!(
            (near_edge(&incoming, (0.0, 0.0)).1 - SIZE.1).abs() < 0.05
          );
          assert!(near_edge(&incoming, (0.0, SIZE.1)).1 < SIZE.1 - 1.0);
          assert!(near_edge(&out, (0.0, SIZE.1)).1.abs() < 0.05);
          assert!(near_edge(&out, (0.0, 0.0)).1 > 1.0);
        }
      }
    }
  }

  #[test]
  fn the_faces_meet_at_their_shared_edge_midway() {
    let turn = turn(CubeAxis::Horizontal, true);
    let [out, incoming] = face_matrices(turn, 0.5, SIZE);
    // The outgoing face's right edge is the incoming face's left edge.
    for y in [0.0, 450.0, 900.0] {
      assert!(near(
        project(&out, (SIZE.0, y)),
        project(&incoming, (0.0, y))
      ));
    }
    // It turns left: the shared edge has moved left of the right side.
    assert!(project(&out, (SIZE.0, 450.0)).0 < SIZE.0);
  }

  #[test]
  fn backward_turns_the_other_way() {
    let turn = turn(CubeAxis::Horizontal, false);
    let [out, incoming] = face_matrices(turn, 0.5, SIZE);
    assert!(near(
      project(&out, (0.0, 450.0)),
      project(&incoming, (SIZE.0, 450.0))
    ));
    assert!(project(&out, (0.0, 450.0)).0 > 0.0);
  }

  #[test]
  fn the_nearest_edge_stays_on_screen_mid_turn() {
    let turn = turn(CubeAxis::Horizontal, true);
    for step in 0_u8..=10 {
      let progress = f32::from(step) / 10.0;
      let [out, incoming] = face_matrices(turn, progress, SIZE);
      for (matrix, x) in [(&out, SIZE.0), (&incoming, 0.0)] {
        let (px, py) = project(matrix, (x, 0.0));
        assert!(
          (-0.5..=SIZE.0 + 0.5).contains(&px) && py >= -0.5,
          "{progress}: ({px}, {py})"
        );
      }
    }
  }

  #[test]
  fn faces_darken_as_they_turn_away() {
    assert_eq!(face_shades(0.0), [0.0, SHADE]);
    let [out, incoming] = face_shades(0.5);
    assert!((out - incoming).abs() < f32::EPSILON && out > 0.0);
    let [out, incoming] = face_shades(1.0);
    assert!((out - SHADE).abs() < 1e-6 && incoming.abs() < 1e-6);
  }
}
