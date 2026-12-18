//! A workspace switch played through the overview: it opens, the
//! selection moves to the workspace switched to, and it closes into it,
//! with no input. A key of the overview's own ends the pass, leaving it
//! open; the WM's keybindings to switch workspaces carry it on.

use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::KillTimer;

use super::{
  input::step_by, motion::Timing, picking::Selection, Overview, PASS_TIMER,
};
use crate::OverviewInput;

/// How long the selection rests on the workspace switched to before the
/// overview closes into it.
const PASS_HOLD: Duration = Duration::from_millis(90);

impl Overview {
  /// Moves the selection to the workspace being passed to, once the open
  /// zoom ends, then closes into it once the selection has got there.
  pub(super) fn step_pass(&mut self) {
    let Some(name) = self.pass.clone() else {
      return;
    };
    let Some(screen) = self.screen_with(&name) else {
      tracing::debug!("No card of workspace {name} to pass to.");
      self.end_pass();
      return;
    };

    self.select(
      Selection {
        screen,
        workspace: name,
        window: None,
      },
      false,
    );
    let length = self.frame.as_ref().map_or(Duration::ZERO, |frame| {
      let (duration_ms, easing) = frame.style.cards.move_timing();
      Timing::new(duration_ms, easing).duration
    });
    if !self.set_timer(PASS_TIMER, length + PASS_HOLD) {
      self.finish_pass();
    }
  }

  /// Closes into the workspace passed to.
  pub(super) fn finish_pass(&mut self) {
    // SAFETY: The timer is on the thread's own control window.
    unsafe {
      let _ = KillTimer(self.control, PASS_TIMER);
    }
    if let Some(name) = self.pass.take() {
      self.go_to_workspace(name);
    }
  }

  /// Ends the pass, leaving the overview open as any other.
  pub(super) fn end_pass(&mut self) {
    // SAFETY: The timer is on the thread's own control window.
    unsafe {
      let _ = KillTimer(self.control, PASS_TIMER);
    }
    self.pass = None;
  }

  /// Takes in `input`, one of the WM's keybindings, during a pass: one
  /// switching workspaces passes on to that one instead. Returns whether
  /// it was taken; any other ends the pass.
  pub(super) fn on_pass_input(&mut self, input: &OverviewInput) -> bool {
    if self.pass.is_none() {
      return false;
    }
    // As the wheel steps, from the card passed to.
    let stepped = |by: i32| -> Option<String> {
      let selection = self.selection.as_ref()?;
      let screen = selection.screen;
      let cards = self.steppable(screen);
      let index = self.card_index(screen, &selection.workspace)?;
      let at = cards.iter().position(|&card| card == index)?;
      let card = *cards.get(step_by(at, cards.len(), by))?;
      self.workspace_name(screen, card)
    };
    let next = match input {
      OverviewInput::FocusWorkspace(name) => Some(name.clone()),
      OverviewInput::NextWorkspace => stepped(1),
      OverviewInput::PreviousWorkspace => stepped(-1),
      _ => None,
    };

    let Some(name) = next else {
      self.end_pass();
      return false;
    };
    self.pass = Some(name);
    // Past the open zoom, it moves on at once; else as it ends.
    if self.is_marked {
      self.step_pass();
    }
    true
  }

  /// Index of a screen with a card of workspace `name`: the one with the
  /// keyboard if it has one.
  fn screen_with(&self, name: &str) -> Option<usize> {
    let count = self.frame.as_ref()?.screens.len();
    std::iter::once(self.keyboard)
      .chain(0..count)
      .find(|&screen| self.card_index(screen, name).is_some())
  }
}
