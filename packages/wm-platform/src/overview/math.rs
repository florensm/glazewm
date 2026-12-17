//! 4x4 transforms as composition applies them, to hit-test cards where
//! they are drawn.
//!
//! Points are row vectors (`p * M`), so `mul(a, b)` applies `a` first.
//! Rotations match `Matrix4x4.CreateFromAxisAngle` about each axis, which
//! the cards' expressions use.

pub(crate) type Matrix = [[f32; 4]; 4];

pub(crate) const IDENTITY: Matrix = [
  [1.0, 0.0, 0.0, 0.0],
  [0.0, 1.0, 0.0, 0.0],
  [0.0, 0.0, 1.0, 0.0],
  [0.0, 0.0, 0.0, 1.0],
];

/// `a`, then `b`.
pub(crate) fn mul(a: &Matrix, b: &Matrix) -> Matrix {
  let mut out = [[0.0; 4]; 4];
  for (row, out_row) in out.iter_mut().enumerate() {
    for (col, cell) in out_row.iter_mut().enumerate() {
      *cell = (0..4).map(|k| a[row][k] * b[k][col]).sum();
    }
  }
  out
}

pub(crate) fn translate(x: f32, y: f32, z: f32) -> Matrix {
  let mut m = IDENTITY;
  m[3] = [x, y, z, 1.0];
  m
}

pub(crate) fn scale(x: f32, y: f32, z: f32) -> Matrix {
  let mut m = IDENTITY;
  m[0][0] = x;
  m[1][1] = y;
  m[2][2] = z;
  m
}

/// A positive angle turns the top edge away from the viewer.
pub(crate) fn rotate_x(degrees: f32) -> Matrix {
  let (sin, cos) = degrees.to_radians().sin_cos();
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, cos, sin, 0.0],
    [0.0, -sin, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// A positive angle turns clockwise on screen, whose `y` points down.
pub(crate) fn rotate_z(degrees: f32) -> Matrix {
  let (sin, cos) = degrees.to_radians().sin_cos();
  [
    [cos, sin, 0.0, 0.0],
    [-sin, cos, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// A positive angle turns the front to face right.
pub(crate) fn rotate_y(degrees: f32) -> Matrix {
  let (sin, cos) = degrees.to_radians().sin_cos();
  [
    [cos, 0.0, -sin, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [sin, 0.0, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// `m` applied about `center` instead of the origin, as a composition
/// transform with a center does.
pub(crate) fn about(center: [f32; 3], m: &Matrix) -> Matrix {
  let [x, y, z] = center;
  mul(&mul(&translate(-x, -y, -z), m), &translate(x, y, z))
}

/// Seen from `distance` in front of (`x`, `y`): nearer (positive `z`) is
/// larger, and everything shrinks toward that point as it moves away.
pub(crate) fn perspective(x: f32, y: f32, distance: f32) -> Matrix {
  let mut project = IDENTITY;
  project[2][3] = -1.0 / distance.max(1.0);
  about([x, y, 0.0], &project)
}

/// Where `m` puts `point` on screen; `None` behind the viewer.
pub(crate) fn project(
  matrix: &Matrix,
  point: [f32; 3],
) -> Option<(f32, f32)> {
  let column = |c: usize| {
    (0..3).map(|row| point[row] * matrix[row][c]).sum::<f32>()
      + matrix[3][c]
  };
  let w = column(3);
  (w > 1e-4).then(|| (column(0) / w, column(1) / w))
}

/// Whether `point` lies in the convex quad `corners`, in either winding.
pub(crate) fn contains(
  corners: &[(f32, f32); 4],
  point: (f32, f32),
) -> bool {
  let mut sign = 0_i8;
  for i in 0..4 {
    let (ax, ay) = corners[i];
    let (bx, by) = corners[(i + 1) % 4];
    let cross = (bx - ax) * (point.1 - ay) - (by - ay) * (point.0 - ax);
    if cross.abs() < 1e-6 {
      continue;
    }
    let side = if cross > 0.0 { 1 } else { -1 };
    if sign == 0 {
      sign = side;
    } else if side != sign {
      return false;
    }
  }
  sign != 0
}

#[cfg(test)]
mod tests {
  use super::{
    contains, mul, perspective, project, rotate_x, rotate_y, translate,
  };

  fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2
  }

  #[test]
  fn turning_right_points_the_front_right() {
    // The front faces +z (the viewer); a quarter turn moves it to +x.
    let front = mul(&translate(0.0, 0.0, 1.0), &rotate_y(90.0));
    assert!((front[3][0] - 1.0).abs() < 1e-5);
    assert!(front[3][2].abs() < 1e-5);
  }

  #[test]
  fn tilting_back_sends_the_top_away() {
    let top = mul(&translate(0.0, -1.0, 0.0), &rotate_x(30.0));
    assert!(top[3][2] < 0.0);
  }

  #[test]
  fn perspective_keeps_its_center_and_the_flat_plane() {
    let m = perspective(400.0, 300.0, 1000.0);
    assert!(close(
      project(&m, [10.0, 20.0, 0.0]).expect("in front"),
      (10.0, 20.0)
    ));
    let near = mul(&translate(0.0, 0.0, 200.0), &m);
    let (x, _) = project(&near, [800.0, 300.0, 0.0]).expect("in front");
    assert!(x > 800.0);
  }

  #[test]
  fn contains_works_in_either_winding() {
    let quad = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    assert!(contains(&quad, (5.0, 5.0)));
    assert!(!contains(&quad, (15.0, 5.0)));
    let reversed = [quad[3], quad[2], quad[1], quad[0]];
    assert!(contains(&reversed, (5.0, 5.0)));
  }
}
