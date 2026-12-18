//! A workspace switch played through the overview: it opens with the
//! workspace switched to in front, so the zoom out of the one left and
//! the cards moving along to it are one motion, then closes into it, with
//! no input. A key of the overview's own ends the pass, leaving it open;
//! the WM's keybindings to switch workspaces carry it on.

use super::{input::step_by, picking::Selection, Overview};
use crate::OverviewInput;

impl Overview {
  /// Selects the workspace being passed to, before the open zoom: the
  /// layout then opens with it in front.
  pub(super) fn select_pass(&mut self) {
    let Some(name) = self.pass.clone() else {
      return;
    };
    let Some(screen) = self.screen_with(&name) else {
      tracing::debug!("No card of workspace {name} to pass to.");
      self.pass = None;
      return;
    };
    self.selection = Some(Selection {
      screen,
      workspace: name,
      window: None,
    });
    self.keyboard = screen;
  }

  /// Closes into the workspace passed to, once the open zoom has landed.
  pub(super) fn finish_pass(&mut self) {
    if let Some(name) = self.pass.take() {
      self.go_to_workspace(name);
    }
  }

  /// Ends the pass, leaving the overview open as any other.
  pub(super) fn end_pass(&mut self) {
    self.pass = None;
  }

  /// Takes in `input`, one of the WM's keybindings, during a pass: one
  /// switching workspaces passes on to that one instead, the cards moving
  /// on from where they are. Returns whether it was taken; any other ends
  /// the pass.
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
    let Some((name, screen)) =
      next.and_then(|name| Some((name.clone(), self.screen_with(&name)?)))
    else {
      self.end_pass();
      return false;
    };

    self.pass = Some(name.clone());
    self.select(
      Selection {
        screen,
        workspace: name,
        window: None,
      },
      false,
    );
    // Past the open zoom, which closes it as it lands, it closes now.
    if self.is_marked {
      self.finish_pass();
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
