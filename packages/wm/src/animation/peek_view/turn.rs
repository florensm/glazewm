//! Windows opening, closing or minimizing by a turned style (`flip`,
//! `door`, `spin`), and tiles leaning as they move (`animations.tilt`),
//! which a peek can't draw: a `TurnedStandIn` draws them from a capture
//! of the window, over the peek.
//!
//! The capture's first frame comes a few compositions after it starts.
//! Until then the transit's clock waits: an opening window shows nothing
//! yet, a leaving one stays as it is. One that never comes (e.g. a window
//! that can't be captured) plays as a fade on the peek instead.

use std::time::{Duration, Instant};

use wm_common::{TiltConfig, WindowTransitionStyle};
use wm_platform::{Lean, Rect, Turn, TurnedStandIn};

use crate::{models::WindowContainer, traits::WindowGetters};

/// Longest a transit waits for its capture's first frame before it
/// plays as a fade instead.
const FIRST_FRAME_WAIT: Duration = Duration::from_millis(150);

/// A window drawn turned, over its peek.
pub(super) struct Turned {
  stand_in: TurnedStandIn,
  turn: Turn,
  started: Instant,
  /// Whether the stand-in has been placed over the peek, which may then
  /// hide under it.
  is_up: bool,
}

impl Turned {
  /// Starts capturing `window` for a transit by `style` over `clip`, its
  /// monitor's area, or `None` for a style that doesn't turn, or a window
  /// that can't be captured.
  pub(super) fn start(
    window: &WindowContainer,
    style: &WindowTransitionStyle,
    clip: &Rect,
    now: Instant,
  ) -> Option<Self> {
    let turn = turn_of(style)?;
    let native = window.native();
    // A minimized window has nothing to capture: its restore fades.
    if native.is_minimized() {
      return None;
    }

    match TurnedStandIn::create(native.hwnd(), clip) {
      Ok(stand_in) => Some(Self {
        stand_in,
        turn,
        started: now,
        is_up: false,
      }),
      Err(err) => {
        tracing::warn!("{window} can't turn, so fades instead: {err}");
        None
      }
    }
  }

  /// Whether the capture's first frame has come, so the stand-in can
  /// show.
  pub(super) fn has_frame(&self) -> bool {
    self.stand_in.has_frame()
  }

  /// Whether the first frame has been waited for too long.
  pub(super) fn has_waited_out(&self, now: Instant) -> bool {
    !self.has_frame()
      && now.duration_since(self.started) > FIRST_FRAME_WAIT
  }

  pub(super) fn is_up(&self) -> bool {
    self.is_up
  }

  /// Draws the window, its visible frame at `frame` at rest, `amount` in
  /// (1 flat at rest, 0 turned all the way away), at `opacity`. Returns
  /// whether it was up already: placed a tick ago, so composited over the
  /// peek.
  pub(super) fn place(
    &mut self,
    frame: &Rect,
    amount: f32,
    opacity: f32,
  ) -> bool {
    self.stand_in.place(frame, self.turn, 1.0 - amount, opacity);
    std::mem::replace(&mut self.is_up, true)
  }
}

/// Speed, in pixels a second, at which a tile leans, or sinks as it
/// resizes, all the way.
const FULL_SPEED: f32 = 3000.0;

/// How much of each frame's speed a lean takes on: smoothed, so a frame
/// late or early doesn't shake it.
const SPEED_SMOOTHING: f32 = 0.5;

/// A moving tile drawn leaning toward where it goes, over its peek.
pub(super) struct Leaning {
  stand_in: TurnedStandIn,
  lean_degrees: f32,
  resize_depth: f32,
  started: Instant,
  /// Its rect when last drawn, and when.
  last: Option<(Rect, Instant)>,
  /// How fast its middle moves, and its size changes, in pixels a
  /// second, smoothed.
  velocity: (f32, f32),
  growth: f32,
  is_up: bool,
  /// How many ticks running it has been drawn flat, at the end of its
  /// motion.
  flat_ticks: u8,
}

impl Leaning {
  /// Starts capturing `window` for a move by `tilt`, which `resizes` it,
  /// over `clip`, its monitor's area. `None` for a move that wouldn't
  /// lean or sink, or a window that can't be captured.
  pub(super) fn start(
    window: &WindowContainer,
    tilt: &TiltConfig,
    resizes: bool,
    clip: &Rect,
    now: Instant,
  ) -> Option<Self> {
    let lean_degrees = tilt.lean_degrees();
    let resize_depth = if resizes { tilt.resize_depth() } else { 0.0 };
    let native = window.native();
    if (lean_degrees <= 0.0 && resize_depth <= 0.0)
      || native.is_minimized()
    {
      return None;
    }

    match TurnedStandIn::create(native.hwnd(), clip) {
      Ok(stand_in) => Some(Self {
        stand_in,
        lean_degrees,
        resize_depth,
        started: now,
        last: None,
        velocity: (0.0, 0.0),
        growth: 0.0,
        is_up: false,
        flat_ticks: 0,
      }),
      Err(err) => {
        tracing::debug!("{window} can't lean, so moves flat: {err}");
        None
      }
    }
  }

  pub(super) fn has_frame(&self) -> bool {
    self.stand_in.has_frame()
  }

  /// Whether the first frame has been waited for too long.
  pub(super) fn has_waited_out(&self, now: Instant) -> bool {
    !self.has_frame()
      && now.duration_since(self.started) > FIRST_FRAME_WAIT
  }

  /// Whether it has been drawn flat for a composition already, so the
  /// peek drawn under it since can be left on its own.
  pub(super) fn is_flat(&self) -> bool {
    self.flat_ticks >= 2
  }

  /// Draws the window, its visible frame at `frame`, its motion at `rect`
  /// at `now`, leaning by how fast it goes, or flat once `is_settled`.
  /// Returns whether it was up already: placed a tick ago, so composited
  /// over the peek.
  pub(super) fn place(
    &mut self,
    frame: &Rect,
    rect: &Rect,
    now: Instant,
    is_settled: bool,
    opacity: f32,
  ) -> bool {
    self.track(rect, now);
    let lean = if is_settled {
      Lean::default()
    } else {
      lean_for(
        self.velocity,
        self.growth,
        self.lean_degrees,
        self.resize_depth,
      )
    };
    self.stand_in.place_leaning(frame, lean, opacity);
    self.flat_ticks = if is_settled {
      self.flat_ticks.saturating_add(1)
    } else {
      0
    };
    std::mem::replace(&mut self.is_up, true)
  }

  /// Takes in how far `rect` moved and grew since it was last drawn.
  #[allow(clippy::cast_precision_loss)]
  fn track(&mut self, rect: &Rect, now: Instant) {
    if let Some((last, at)) = &self.last {
      let seconds = now.saturating_duration_since(*at).as_secs_f32();
      if seconds > 0.0 {
        let middle = |r: &Rect| {
          (
            (r.left + r.right) as f32 / 2.0,
            (r.top + r.bottom) as f32 / 2.0,
          )
        };
        let ((x, y), (last_x, last_y)) = (middle(rect), middle(last));
        let grew = ((rect.width() - last.width()).abs()
          + (rect.height() - last.height()).abs())
          as f32
          / 2.0;
        let toward = |smoothed: f32, raw: f32| {
          smoothed + (raw - smoothed) * SPEED_SMOOTHING
        };
        self.velocity = (
          toward(self.velocity.0, (x - last_x) / seconds),
          toward(self.velocity.1, (y - last_y) / seconds),
        );
        self.growth = toward(self.growth, grew / seconds);
      }
    }
    self.last = Some((rect.clone(), now));
  }
}

/// How a tile going at `velocity` and growing or shrinking at `growth`,
/// both in pixels a second, leans: its leading edges away from the
/// viewer, up to `lean_degrees`, and back by up to `resize_depth`, at
/// `FULL_SPEED`.
fn lean_for(
  (x, y): (f32, f32),
  growth: f32,
  lean_degrees: f32,
  resize_depth: f32,
) -> Lean {
  let share = |speed: f32| (speed / FULL_SPEED).clamp(-1.0, 1.0);
  Lean {
    yaw_degrees: -lean_degrees * share(x),
    pitch_degrees: -lean_degrees * share(y),
    sink: resize_depth * share(growth.abs()),
  }
}

/// How `style` turns a window, if it does.
fn turn_of(style: &WindowTransitionStyle) -> Option<Turn> {
  match style {
    WindowTransitionStyle::Flip => Some(Turn::Flip),
    WindowTransitionStyle::Door => Some(Turn::Door),
    WindowTransitionStyle::Spin => Some(Turn::Spin),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_turned_styles_turn() {
    assert_eq!(turn_of(&WindowTransitionStyle::Door), Some(Turn::Door));
    assert_eq!(turn_of(&WindowTransitionStyle::Zoom), None);
    assert_eq!(turn_of(&WindowTransitionStyle::SlideLeft), None);
  }

  #[test]
  fn a_tile_leans_its_leading_edges_away_up_to_its_limit() {
    let lean = lean_for((FULL_SPEED / 2.0, 0.0), 0.0, 10.0, 0.1);
    assert!((lean.yaw_degrees + 5.0).abs() < 1e-4);
    assert!(lean.pitch_degrees.abs() < 1e-4 && lean.sink.abs() < 1e-4);

    let lean = lean_for((0.0, -FULL_SPEED * 4.0), FULL_SPEED, 10.0, 0.1);
    assert!((lean.pitch_degrees - 10.0).abs() < 1e-4);
    assert!((lean.sink - 0.1).abs() < 1e-4);

    assert_eq!(lean_for((0.0, 0.0), 0.0, 10.0, 0.1), Lean::default());
  }
}
