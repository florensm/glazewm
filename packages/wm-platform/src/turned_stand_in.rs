//! Stand-ins that draw a window turned in 3D, which DWM thumbnails can't:
//! from a live capture of the window (`Windows.Graphics.Capture`) on a
//! composition sprite, on a click-through topmost window over the
//! monitor.
//!
//! A capture's first frame arrives a few compositions after it starts,
//! so a stand-in shows nothing until [`TurnedStandIn::has_frame`]: its
//! caller keeps drawing the window some other way until then.

use std::sync::OnceLock;

use windows::{
  core::w,
  Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
      DestroyWindow, SetLayeredWindowAttributes, SetWindowPos,
      HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
      SWP_SHOWWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
      WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
      WS_EX_TRANSPARENT,
    },
  },
};

use crate::{
  platform_impl::turned_visual::TurnedVisual, window_class, Rect,
};

const CLASS_NAME: windows::core::PCWSTR = w!("GlazeWM_TurnedStandIn");

/// How a window turns as it goes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
  /// About its vertical middle, until edge-on.
  Flip,
  /// About its left edge, swinging away from the viewer like a door.
  Door,
  /// In its own plane, shrinking a little.
  Spin,
}

/// How a moving window leans, about its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
  /// About its upright middle: positive brings its right edge toward the
  /// viewer.
  pub yaw_degrees: f32,
  /// About its level middle: positive brings its bottom edge toward the
  /// viewer.
  pub pitch_degrees: f32,
  /// How far it sinks back, as a fraction of its size it shrinks by.
  pub sink: f32,
}

/// Largest angle a flip turns to, edge-on.
const FLIP_DEGREES: f32 = 90.0;
/// Largest angle a door swings to, short of edge-on so its hinge side
/// still shows.
const DOOR_DEGREES: f32 = 78.0;
/// Largest angle a spin turns to.
const SPIN_DEGREES: f32 = 16.0;
/// How much a spin shrinks at its largest angle.
const SPIN_SHRINK: f32 = 0.18;
/// How far the viewer sits from a turned window, in its widths: nearer
/// bends it more.
const VIEW_DISTANCE: f32 = 1.2;

/// A window drawn turned from its capture, on a window of its own over
/// a monitor. Hidden until first placed.
pub struct TurnedStandIn {
  /// Dropped before `hwnd`, which it is rooted on.
  visual: Option<TurnedVisual>,
  hwnd: isize,
  /// Top-left of the area its window covers.
  origin: (i32, i32),
  is_shown: bool,
}

impl TurnedStandIn {
  /// Starts capturing `source` for a stand-in over `clip`, a monitor's
  /// area. Fails for a window that can't be captured, e.g. a minimized
  /// one.
  pub fn create(source: crate::HWND, clip: &Rect) -> crate::Result<Self> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    window_class::ensure_class_registered(
      &REGISTERED,
      CLASS_NAME,
      window_class::default_wnd_proc,
    );

    // Layered and transparent, so clicks and `WindowFromPoint` pass it.
    let hwnd = window_class::create_popup(
      CLASS_NAME,
      WS_EX_NOACTIVATE
        | WS_EX_TOOLWINDOW
        | WS_EX_TRANSPARENT
        | WS_EX_LAYERED
        | WS_EX_NOREDIRECTIONBITMAP
        | WS_EX_TOPMOST,
      clip,
      "turned stand-in",
    )?;

    let visual = (|| {
      // SAFETY: `hwnd` was just created on this thread.
      unsafe {
        SetLayeredWindowAttributes(hwnd, None, u8::MAX, LWA_ALPHA)
      }?;
      TurnedVisual::create(hwnd, source)
    })();

    match visual {
      Ok(visual) => Ok(Self {
        visual: Some(visual),
        hwnd: hwnd.0,
        origin: (clip.left, clip.top),
        is_shown: false,
      }),
      Err(err) => {
        // SAFETY: `hwnd` was created on this thread and nothing else
        // holds it.
        let _ = unsafe { DestroyWindow(hwnd) };
        Err(err)
      }
    }
  }

  /// Whether a frame of the window has arrived, so placing it shows it.
  #[must_use]
  pub fn has_frame(&self) -> bool {
    self.visual.as_ref().is_some_and(TurnedVisual::has_frame)
  }

  /// Shows the window, its visible frame at `frame` at rest, turned by
  /// `turn` `away` of the way (0 flat at `frame`, 1 at its largest
  /// angle), at `opacity`. Nothing shows before its first frame.
  pub fn place(
    &mut self,
    frame: &Rect,
    turn: Turn,
    away: f32,
    opacity: f32,
  ) {
    self.show(frame, opacity, |size, offset| {
      turn_matrix(turn, away, size, offset)
    });
  }

  /// Shows the window, its visible frame at `frame`, leaning by `lean`,
  /// at `opacity`. Nothing shows before its first frame.
  pub fn place_leaning(&mut self, frame: &Rect, lean: Lean, opacity: f32) {
    self.show(frame, opacity, |size, offset| {
      lean_matrix(lean, size, offset)
    });
  }

  /// Shows the window at `frame`, drawn by the matrix `matrix` gives for
  /// its size and offset within the stand-in.
  fn show(
    &mut self,
    frame: &Rect,
    opacity: f32,
    matrix: impl FnOnce((f32, f32), (f32, f32)) -> [[f32; 4]; 4],
  ) {
    let Some(visual) = self.visual.as_ref().filter(|v| v.has_frame())
    else {
      return;
    };

    #[allow(clippy::cast_precision_loss)]
    let (size, offset) = (
      (frame.width().max(1) as f32, frame.height().max(1) as f32),
      (
        (frame.left - self.origin.0) as f32,
        (frame.top - self.origin.1) as f32,
      ),
    );
    let matrix = matrix(size, offset);
    if let Err(err) = visual.show(size, &matrix, opacity) {
      tracing::warn!("Failed to place a turned stand-in: {err}");
      return;
    }

    if !self.is_shown {
      self.is_shown = true;
      // SAFETY: `self.hwnd` is this stand-in's window until drop.
      let shown = unsafe {
        SetWindowPos(
          HWND(self.hwnd),
          HWND_TOPMOST,
          0,
          0,
          0,
          0,
          SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
      };
      if let Err(err) = shown {
        tracing::warn!("Failed to show a turned stand-in: {err}");
      }
    }
  }
}

impl Drop for TurnedStandIn {
  fn drop(&mut self) {
    // Its sprite and capture go while the window they're rooted on is
    // still there.
    self.visual = None;
    // SAFETY: `self.hwnd` is this stand-in's window, created on this
    // thread.
    let _ = unsafe { DestroyWindow(HWND(self.hwnd)) };
  }
}

/// The matrix drawing a `size` window turned by `turn` `away` of the way,
/// its top-left at rest at `offset`, in row-vector form (`point * M`).
/// Flat at `offset` at 0.
fn turn_matrix(
  turn: Turn,
  away: f32,
  (width, height): (f32, f32),
  (x, y): (f32, f32),
) -> [[f32; 4]; 4] {
  let perspective = perspective(width * VIEW_DISTANCE);

  // About a pivot in the window: there and back again around the turn.
  let about = |(px, py): (f32, f32), core: [[f32; 4]; 4]| {
    mul(
      &mul(&translate(-px, -py), &core),
      &translate(x + px, y + py),
    )
  };
  let center = (width / 2.0, height / 2.0);

  match turn {
    Turn::Flip => about(
      center,
      mul(&rotate_y((away * FLIP_DEGREES).to_radians()), &perspective),
    ),
    // Away from the viewer, so it shrinks, never grows, as it swings.
    Turn::Door => about(
      (0.0, height / 2.0),
      mul(&rotate_y(-(away * DOOR_DEGREES).to_radians()), &perspective),
    ),
    Turn::Spin => about(
      center,
      mul(
        &scale(1.0 - away * SPIN_SHRINK),
        &rotate_z(-(away * SPIN_DEGREES).to_radians()),
      ),
    ),
  }
}

/// The matrix drawing a `size` window leaning by `lean`, its top-left at
/// rest at `offset`. Flat at `offset` for no lean.
fn lean_matrix(
  lean: Lean,
  (width, height): (f32, f32),
  (x, y): (f32, f32),
) -> [[f32; 4]; 4] {
  let (cx, cy) = (width / 2.0, height / 2.0);
  let core = mul(
    &mul(
      &scale(1.0 - lean.sink.clamp(0.0, 0.9)),
      &rotate_y(lean.yaw_degrees.to_radians()),
    ),
    &mul(
      &rotate_x(lean.pitch_degrees.to_radians()),
      &perspective(width.max(height) * VIEW_DISTANCE),
    ),
  );
  mul(
    &mul(&translate(-cx, -cy), &core),
    &translate(x + cx, y + cy),
  )
}

/// `a` then `b`, for row vectors.
fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
  let mut out = [[0.0; 4]; 4];
  for (i, row) in out.iter_mut().enumerate() {
    for (j, cell) in row.iter_mut().enumerate() {
      *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
    }
  }
  out
}

fn translate(x: f32, y: f32) -> [[f32; 4]; 4] {
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [x, y, 0.0, 1.0],
  ]
}

fn scale(factor: f32) -> [[f32; 4]; 4] {
  [
    [factor, 0.0, 0.0, 0.0],
    [0.0, factor, 0.0, 0.0],
    [0.0, 0.0, factor, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// About the Y axis: a positive angle brings the right edge toward the
/// viewer.
fn rotate_y(radians: f32) -> [[f32; 4]; 4] {
  let (sin, cos) = radians.sin_cos();
  [
    [cos, 0.0, sin, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [-sin, 0.0, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// About the X axis: a positive angle brings the bottom edge toward the
/// viewer.
fn rotate_x(radians: f32) -> [[f32; 4]; 4] {
  let (sin, cos) = radians.sin_cos();
  [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, cos, sin, 0.0],
    [0.0, -sin, cos, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

fn rotate_z(radians: f32) -> [[f32; 4]; 4] {
  let (sin, cos) = radians.sin_cos();
  [
    [cos, sin, 0.0, 0.0],
    [-sin, cos, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
  ]
}

/// Seen from `distance` in front: what comes toward the viewer (positive
/// z) grows, what goes away shrinks.
fn perspective(distance: f32) -> [[f32; 4]; 4] {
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

  const SIZE: (f32, f32) = (800.0, 600.0);
  const OFFSET: (f32, f32) = (100.0, 50.0);

  /// Where `point` of the window is drawn by `matrix`.
  fn project(matrix: &[[f32; 4]; 4], (px, py): (f32, f32)) -> (f32, f32) {
    let row = [px, py, 0.0, 1.0];
    let column =
      |j: usize| (0..4).map(|k| row[k] * matrix[k][j]).sum::<f32>();
    (column(0) / column(3), column(1) / column(3))
  }

  fn assert_near((ax, ay): (f32, f32), (bx, by): (f32, f32)) {
    assert!(
      (ax - bx).abs() < 0.01 && (ay - by).abs() < 0.01,
      "({ax}, {ay}) vs ({bx}, {by})"
    );
  }

  #[test]
  fn every_turn_rests_flat_at_its_offset() {
    for turn in [Turn::Flip, Turn::Door, Turn::Spin] {
      let matrix = turn_matrix(turn, 0.0, SIZE, OFFSET);
      assert_near(project(&matrix, (0.0, 0.0)), OFFSET);
      assert_near(project(&matrix, SIZE), (900.0, 650.0));
    }
  }

  #[test]
  fn a_flip_ends_edge_on_about_its_middle() {
    let matrix = turn_matrix(Turn::Flip, 1.0, SIZE, OFFSET);
    let (left, _) = project(&matrix, (0.0, 300.0));
    let (right, _) = project(&matrix, (800.0, 300.0));
    assert!((left - 500.0).abs() < 0.01 && (right - 500.0).abs() < 0.01);
  }

  #[test]
  fn a_door_keeps_its_hinge_and_only_shrinks() {
    let matrix = turn_matrix(Turn::Door, 0.6, SIZE, OFFSET);
    assert_near(project(&matrix, (0.0, 0.0)), OFFSET);
    assert_near(project(&matrix, (0.0, 600.0)), (100.0, 650.0));

    let (right, top) = project(&matrix, (800.0, 0.0));
    let (_, bottom) = project(&matrix, (800.0, 600.0));
    assert!(right < 900.0 && top > 50.0 && bottom < 650.0);
  }

  #[test]
  fn no_lean_rests_flat_and_a_lean_keeps_its_middle() {
    let flat = lean_matrix(Lean::default(), SIZE, OFFSET);
    assert_near(project(&flat, (0.0, 0.0)), OFFSET);
    assert_near(project(&flat, SIZE), (900.0, 650.0));

    let lean = Lean {
      yaw_degrees: -12.0,
      pitch_degrees: 8.0,
      sink: 0.1,
    };
    let matrix = lean_matrix(lean, SIZE, OFFSET);
    assert_near(project(&matrix, (400.0, 300.0)), (500.0, 350.0));
  }

  #[test]
  fn a_lean_sends_the_edges_it_turns_away_back() {
    // Its right edge goes away, so draws shorter than its left.
    let lean = Lean {
      yaw_degrees: -15.0,
      ..Lean::default()
    };
    let matrix = lean_matrix(lean, SIZE, OFFSET);
    let height =
      |x| project(&matrix, (x, 600.0)).1 - project(&matrix, (x, 0.0)).1;
    assert!(height(800.0) < 600.0 && height(0.0) > 600.0);

    // Its bottom edge comes nearer, so draws wider than its top.
    let lean = Lean {
      pitch_degrees: 15.0,
      ..Lean::default()
    };
    let matrix = lean_matrix(lean, SIZE, OFFSET);
    let width =
      |y| project(&matrix, (800.0, y)).0 - project(&matrix, (0.0, y)).0;
    assert!(width(600.0) > 800.0 && width(0.0) < 800.0);
  }

  #[test]
  fn sinking_shrinks_it_about_its_middle() {
    let lean = Lean {
      sink: 0.1,
      ..Lean::default()
    };
    let matrix = lean_matrix(lean, SIZE, OFFSET);
    assert_near(project(&matrix, (0.0, 0.0)), (140.0, 80.0));
    assert_near(project(&matrix, SIZE), (860.0, 620.0));
  }

  #[test]
  fn a_spin_turns_about_its_middle_while_shrinking() {
    let matrix = turn_matrix(Turn::Spin, 1.0, SIZE, OFFSET);
    assert_near(project(&matrix, (400.0, 300.0)), (500.0, 350.0));

    let (x, y) = project(&matrix, (800.0, 300.0));
    let reach = ((x - 500.0).powi(2) + (y - 350.0).powi(2)).sqrt();
    assert!((reach - 400.0 * (1.0 - SPIN_SHRINK)).abs() < 0.01);
    assert!((y - 350.0).abs() > 1.0);
  }
}
