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

#[cfg(test)]
mod tests {
  use super::{mul, perspective, translate};

  #[test]
  fn perspective_shrinks_what_moves_away_toward_its_center() {
    let far = mul(
      &translate(200.0, 0.0, -1000.0),
      &perspective(0.0, 0.0, 1000.0),
    );
    // At twice the distance, half as far from the center.
    let w = far[3][3];
    assert!(((far[3][0] / w) - 100.0).abs() < 1e-3);
  }
}
