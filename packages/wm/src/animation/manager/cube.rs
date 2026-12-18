//! The `cube` workspace switch: a cut beneath, covered by a cube turning
//! from the outgoing workspace to the incoming one, drawn from captures.

use std::time::{Duration, Instant};

use wm_common::{
  EasingFunction, WorkspaceSwitchAnimationConfig, WorkspaceSwitchDirection,
};
use wm_platform::{
  stacking_ranks, CubeAxis, CubeTurn, CubeWindow, Rect, WorkspaceCube,
};

use super::{frame_timer::FrameTimes, AnimationManager};
use crate::animation::engine::{animation_progress_at, apply_easing};

/// Longest a cube waits for its captures' first frames before turning
/// anyway, without the windows still missing.
const READY_WAIT: Duration = Duration::from_millis(150);

/// A cube covering a workspace switch.
pub(super) struct CubeRun {
  cube: WorkspaceCube,
  turn: CubeTurn,
  created_at: Instant,
  /// When it was first shown, at no turn: its clock starts there.
  shown_at: Option<Instant>,
  /// Whether it has been on screen a composition, so what it covers can
  /// change beneath it.
  is_up: bool,
  duration: Duration,
  easing: EasingFunction,
}

impl CubeRun {
  /// A cube over `area` turning from `outgoing` to `incoming`, each a
  /// workspace's windows with their visible frames. `order_direction` is
  /// the switch's (`+1` toward a higher workspace).
  pub(super) fn create(
    area: &Rect,
    outgoing: Vec<CubeWindow>,
    incoming: Vec<CubeWindow>,
    order_direction: i32,
    axis: &WorkspaceSwitchDirection,
    config: &WorkspaceSwitchAnimationConfig,
  ) -> wm_platform::Result<Self> {
    let cube = WorkspaceCube::create(
      area,
      &bottom_first(outgoing),
      &bottom_first(incoming),
    )?;

    Ok(Self {
      cube,
      turn: CubeTurn {
        axis: match axis {
          WorkspaceSwitchDirection::Horizontal => CubeAxis::Horizontal,
          WorkspaceSwitchDirection::Vertical => CubeAxis::Vertical,
        },
        is_forward: order_direction > 0,
        depth: config.zoom_factor.clamp(0.0, 1.0),
      },
      created_at: Instant::now(),
      shown_at: None,
      is_up: false,
      duration: Duration::from_millis(u64::from(
        config.easing.duration_ms(config.duration_ms),
      )),
      easing: config.easing.clone(),
    })
  }

  /// Turns the cube to `times`. Returns whether it has turned all the
  /// way.
  fn tick(&mut self, times: FrameTimes) -> bool {
    let Some(shown_at) = self.shown_at else {
      if self.cube.is_ready() || self.created_at.elapsed() >= READY_WAIT {
        self.cube.place(self.turn, 0.0);
        self.shown_at = Some(times.now);
      }
      return false;
    };

    self.is_up = true;
    let progress =
      animation_progress_at(shown_at, self.duration, times.now);
    self
      .cube
      .place(self.turn, apply_easing(progress, &self.easing));
    progress >= 1.0
  }
}

/// `windows` in the order they stack in, the lowest first.
fn bottom_first(windows: Vec<CubeWindow>) -> Vec<CubeWindow> {
  let ranks = stacking_ranks(
    &windows.iter().map(|(hwnd, _)| *hwnd).collect::<Vec<_>>(),
  );
  let mut ranked: Vec<_> = ranks.into_iter().zip(windows).collect();
  ranked.sort_by_key(|(rank, _)| *rank);
  ranked.into_iter().map(|(_, window)| window).collect()
}

impl AnimationManager {
  /// Turns the cube covering a workspace switch, dropping it once it has
  /// turned all the way.
  pub(super) fn tick_cube(&mut self, times: FrameTimes) {
    if self.cube.as_mut().is_some_and(|cube| cube.tick(times)) {
      self.cube = None;
    }
  }

  /// Whether a cube is yet to cover its switch, which has to wait for it
  /// before changing what is on screen.
  pub(super) fn awaits_cube(&self) -> bool {
    self.cube.as_ref().is_some_and(|cube| !cube.is_up)
  }
}
