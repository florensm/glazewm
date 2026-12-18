//! Windows opening, closing or minimizing by a turned style (`flip`,
//! `door`, `spin`), which a peek can't draw: a `TurnedStandIn` draws them
//! from a capture of the window, over the peek.
//!
//! The capture's first frame comes a few compositions after it starts.
//! Until then the transit's clock waits: an opening window shows nothing
//! yet, a leaving one stays as it is. One that never comes (e.g. a window
//! that can't be captured) plays as a fade on the peek instead.

use std::time::{Duration, Instant};

use wm_common::WindowTransitionStyle;
use wm_platform::{Rect, Turn, TurnedStandIn};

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
}
