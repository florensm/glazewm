//! What is selected in the overview, and what keys, the mouse and the WM's
//! keybindings pick with it.

use windows::Win32::{
  Foundation::{HWND, LPARAM, WPARAM},
  UI::WindowsAndMessaging::{
    WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL,
  },
};

use super::{
  input::{digit_workspace, step_by, step_in_grid, Direction, Intent},
  motion::Timing,
  screen::Screen,
  search::search,
  Overview,
};
use crate::{text::Fonts, OverviewAction, OverviewInput, OverviewPick};

/// One notch of the mouse wheel.
const WHEEL_DELTA: i16 = 120;

/// What is selected: a workspace's card on a screen, and maybe one of its
/// windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Selection {
  /// Index of the screen, as the frame has them.
  pub screen: usize,
  pub workspace: String,
  pub window: Option<isize>,
}

impl Overview {
  /// Selects what the WM has focused: the focused window's card, or the
  /// displayed workspace of the focused screen.
  pub(super) fn select_focus(&mut self) {
    let Some(frame) = &self.frame else {
      return;
    };

    let with_window = frame.focused_window.and_then(|hwnd| {
      frame
        .screens
        .iter()
        .enumerate()
        .find_map(|(index, screen)| {
          let workspace = screen
            .workspaces
            .iter()
            .find(|workspace| workspace.window(hwnd).is_some())?;
          Some(Selection {
            screen: index,
            workspace: workspace.name.clone(),
            window: Some(hwnd),
          })
        })
    });
    let displayed = || {
      let index = frame
        .screens
        .iter()
        .position(|screen| screen.is_focused)
        .unwrap_or(0);
      let screen = frame.screens.get(index)?;
      let workspace = screen
        .workspaces
        .iter()
        .find(|workspace| workspace.is_displayed)
        .or_else(|| screen.workspaces.first())?;
      Some(Selection {
        screen: index,
        workspace: workspace.name.clone(),
        window: None,
      })
    };

    self.selection = with_window.or_else(displayed);
  }

  /// Selects `selection`, ringing it, and tells the WM if `announce`.
  pub(super) fn select(&mut self, selection: Selection, announce: bool) {
    if self.selection.as_ref() == Some(&selection) {
      return;
    }
    let screen = selection.screen;
    self.selection = Some(selection);
    self.face_selection(true);
    self.mark();
    if screen != self.keyboard {
      self.keyboard = screen;
      if !self.query.is_empty() {
        self.refresh_search(false);
      }
      self.refresh_settings();
    }
    if announce {
      let pick = self.pick();
      self.send(OverviewAction::Pick(pick));
    }
  }

  /// Brings the selected card to the front of its screen, in layouts with
  /// one, turning the rest there if `animate`, else with the next motion.
  pub(super) fn face_selection(&mut self, animate: bool) {
    let Some(selection) = &self.selection else {
      return;
    };
    let (screen, index) = (
      selection.screen,
      self.card_index(selection.screen, &selection.workspace),
    );
    let timing = self.frame.as_ref().map(|frame| {
      let (duration_ms, easing) = frame.style.cards.move_timing();
      Timing::new(duration_ms, easing)
    });
    let (Some(index), Some(timing)) = (index, timing) else {
      return;
    };
    if let Some(screen) = self.screens.get_mut(screen) {
      if let Err(err) = screen.face(index, animate.then_some(timing)) {
        tracing::warn!("Failed to turn a card to the front: {err}");
      }
    }
    if animate {
      self.settle_after_motion();
    }
  }

  /// Marks the selection on its screen, and nothing on the others.
  pub(super) fn mark(&mut self) {
    let selection = self.selection.clone();
    let cards = (0..self.screens.len())
      .map(|index| match &selection {
        Some(selection) if selection.screen == index => (
          self.card_index(index, &selection.workspace),
          selection.window,
        ),
        _ => (None, None),
      })
      .collect::<Vec<_>>();
    let mut moved = Vec::new();
    let mut fonts = self.fonts.as_mut().map(|(_, fonts)| fonts);
    for (index, (screen, (card, window))) in
      self.screens.iter_mut().zip(cards).enumerate()
    {
      match screen.mark(card, window) {
        Ok(true) => moved.push(index),
        Ok(false) => {}
        Err(err) => tracing::debug!("Failed to mark the selection: {err}"),
      }
      if let Some(fonts) = &mut fonts {
        if let Err(err) = screen.show_header(fonts) {
          tracing::debug!("Failed to show the panel's header: {err}");
        }
      }
    }
    self.restate(&moved);
  }

  /// Moves the cards on screens `moved` to where their states now put
  /// them, unless closing, whose zoom they would undo.
  fn restate(&mut self, moved: &[usize]) {
    let timing = self.frame.as_ref().map(|frame| {
      let (duration_ms, easing) = frame.style.cards.move_timing();
      Timing::new(duration_ms, easing)
    });
    let Some(timing) = timing.filter(|_| !self.is_closing) else {
      return;
    };
    if moved.is_empty() {
      return;
    }
    for &index in moved {
      if let Some(screen) = self.screens.get_mut(index) {
        if let Err(err) = screen.restate(timing) {
          tracing::warn!("Failed to move cards to their states: {err}");
        }
      }
    }
    self.settle_after_motion();
  }

  /// Takes every mark and lean away, e.g. as the overview closes, but
  /// the focused window's border, which it keeps on the desktop.
  pub(super) fn unmark(&mut self) {
    let focused =
      self.frame.as_ref().and_then(|frame| frame.focused_window);
    for screen in &mut self.screens {
      if let Err(err) =
        screen.mark(None, focused).and_then(|_| screen.unlean())
      {
        tracing::debug!("Failed to clear a screen's marks: {err}");
      }
    }
  }

  /// What the WM's keybindings act on.
  fn pick(&self) -> Option<OverviewPick> {
    let selection = self.selection.as_ref()?;
    let monitor = self.monitor(selection.screen)?;
    Some(match selection.window {
      Some(hwnd) => OverviewPick::Window { hwnd, monitor },
      None => OverviewPick::Workspace {
        name: selection.workspace.clone(),
        monitor,
      },
    })
  }

  /// The selected window, or the focused one if on the selected card.
  fn picked_window(&self) -> Option<isize> {
    let selection = self.selection.as_ref()?;
    selection.window.or_else(|| {
      let frame = self.frame.as_ref()?;
      let hwnd = frame.focused_window?;
      frame
        .screens
        .get(selection.screen)?
        .workspaces
        .iter()
        .find(|workspace| workspace.name == selection.workspace)?
        .window(hwnd)
        .map(|_| hwnd)
    })
  }

  pub(super) fn on_intent(&mut self, intent: Intent) {
    match intent {
      // The first `Escape` clears the search.
      Intent::Cancel if !self.query.is_empty() => {
        self.query.clear();
        self.refresh_search(false);
      }
      Intent::Cancel => self.finish(OverviewAction::Cancel),
      Intent::Pick => self.go(),
      Intent::Move(direction) => self.move_selection(direction),
      Intent::Step(by) => {
        self.step_card(|index, count| step_by(index, count, by));
      }
      Intent::Digit(digit) => {
        let Some(frame) = &self.frame else {
          return;
        };
        let workspaces = frame
          .screens
          .iter()
          .flat_map(|screen| screen.workspaces.iter().cloned())
          .collect::<Vec<_>>();
        if let Some(name) =
          digit_workspace(digit, &workspaces, &frame.digit_workspaces)
        {
          self.go_to_workspace(name);
        }
      }
    }
  }

  /// Takes in a typed character: to the search, or `Backspace` (with
  /// `Ctrl`, a whole word) out of it.
  pub(super) fn on_char(&mut self, typed: char) {
    match typed {
      '\u{8}' => {
        self.query.pop();
      }
      '\u{7f}' => {
        let kept = self
          .query
          .trim_end()
          .rfind(char::is_whitespace)
          .map_or(0, |at| at + 1);
        self.query.truncate(kept);
      }
      typed if typed.is_control() => return,
      typed => self.query.push(typed),
    }
    self.refresh_search(true);
  }

  /// Greys what the search misses, shows the search box, and selects the
  /// best match if `select`.
  pub(super) fn refresh_search(&mut self, select: bool) {
    let Some(frame) = &self.frame else {
      return;
    };
    let first =
      self.selection.as_ref().map_or(self.keyboard, |s| s.screen);
    let matches = search(
      &self.query,
      &frame.screens,
      first,
      &frame.style.search,
      &frame.style.cards.windows,
    );
    let is_searching = !self.query.trim().is_empty();
    let found = is_searching.then(|| matches.found());

    let style = frame.style.clone();
    let family = style.font_family.clone();
    let fonts = match &mut self.fonts {
      Some((shown, fonts)) if *shown == family => fonts,
      fonts => &mut fonts.insert((family.clone(), Fonts::new(&family))).1,
    };
    let mut moved = Vec::new();
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let search = (index == self.keyboard && !self.query.is_empty())
        .then_some((self.query.as_str(), found.as_ref()));
      let result = screen
        .set_misses(
          is_searching.then_some(&matches.windows),
          &style.search,
          fonts,
        )
        .and_then(|is_moved| {
          if is_moved {
            moved.push(index);
          }
          screen.show_search(search, &style, fonts)
        });
      if let Err(err) = result {
        tracing::debug!("Failed to show the search: {err}");
      }
    }
    self.restate(&moved);

    if select {
      if let Some((screen, workspace, window)) = matches.best {
        self.select(
          Selection {
            screen,
            workspace,
            window,
          },
          true,
        );
      }
    }
  }

  /// Takes in a keybinding of the WM's pressed while the overview has the
  /// keyboard.
  pub(super) fn on_input(&mut self, input: OverviewInput) {
    match input {
      OverviewInput::FollowFocus => {
        self.select_focus();
        self.mark();
      }
      OverviewInput::FocusWorkspace(name) => self.go_to_workspace(name),
      OverviewInput::FocusSpecialWorkspace => {
        if let Some(name) = self.special_workspace() {
          self.go_to_workspace(name);
        }
      }
      OverviewInput::MoveToWorkspace(name) => self.move_picked_to(name),
      OverviewInput::MoveToSpecialWorkspace => {
        if let Some(name) = self.special_workspace() {
          self.move_picked_to(name);
        }
      }
      OverviewInput::NextWorkspace => self.on_intent(Intent::Step(1)),
      OverviewInput::PreviousWorkspace => self.on_intent(Intent::Step(-1)),
      OverviewInput::CloseWindow => {
        if let Some(hwnd) = self.picked_window() {
          self.send(OverviewAction::CloseWindow(hwnd));
        }
      }
    }
  }

  /// Takes in a mouse message to screen window `hwnd`. Returns whether it
  /// was one.
  pub(super) fn on_mouse(
    &mut self,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> bool {
    let Some(receiver) =
      self.screens.iter().position(|screen| screen.is(hwnd))
    else {
      return false;
    };
    let (screen, point) = self.locate(receiver, client_point(lparam));

    match msg {
      WM_MOUSEMOVE => {
        if !(self.press.is_some() && self.on_drag_move(screen, point)) {
          self.hover(screen, point);
        }
      }
      WM_LBUTTONDOWN => {
        if !self.on_settings_click(screen, point) {
          self.on_press(hwnd, screen, point);
        }
      }
      WM_LBUTTONUP => {
        let press = self.press.take();
        if self.drag.is_some() {
          self.drop_at(screen, point);
        } else if press.is_some_and(|press| press.screen == screen) {
          self.click(screen, point);
        }
        Self::release_capture();
      }
      // Another window took the mouse mid-drag.
      WM_CAPTURECHANGED => {
        self.press = None;
        self.end_drag();
      }
      WM_MOUSEWHEEL => {
        // The high word of `wparam` is the wheel's turn, in notches of
        // `WHEEL_DELTA`, positive away from the user.
        #[allow(clippy::cast_possible_truncation)]
        let delta = ((wparam.0 >> 16) as u16).cast_signed();
        // Touchpads turn it in parts of a notch: one step for any part.
        let notches = match delta.saturating_neg() / WHEEL_DELTA {
          0 => -delta.signum(),
          notches => notches.clamp(-3, 3),
        };
        if self.is_settings_open() {
          self.move_settings_row(isize::from(notches));
        } else if !self.is_dock() {
          self.on_intent(Intent::Step(i32::from(notches)));
        }
      }
      _ => return false,
    }
    true
  }

  /// The screen under `point`, in screen `receiver`'s pixels, and the
  /// point in its pixels: with the mouse captured, `receiver` gets every
  /// move, wherever the cursor is.
  #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
  fn locate(
    &self,
    receiver: usize,
    point: (f32, f32),
  ) -> (usize, (f32, f32)) {
    let Some(origin) = self.screens.get(receiver).map(Screen::bounds)
    else {
      return (receiver, point);
    };
    let global =
      (origin.x() as f32 + point.0, origin.y() as f32 + point.1);
    let at = crate::Point {
      x: global.0.floor() as i32,
      y: global.1.floor() as i32,
    };
    let screen = self
      .screens
      .iter()
      .position(|screen| screen.bounds().contains_point(&at))
      .unwrap_or(receiver);
    let bounds = self.screens[screen].bounds();
    (
      screen,
      (global.0 - bounds.x() as f32, global.1 - bounds.y() as f32),
    )
  }

  /// Selects what is under the cursor at `point` on `screen`, and leans
  /// its card toward it. In layouts with a card in front, only that one's
  /// windows are selected by hovering: selecting another card would turn
  /// it away from under the cursor.
  fn hover(&mut self, screen: usize, point: (f32, f32)) {
    let Some(card) =
      self.screens.get(screen).and_then(|s| s.card_at(point))
    else {
      self.lean(None);
      return;
    };

    self.lean(Some((screen, card, point)));
    // A dock's selection stays on the WM's focus.
    if self.is_dock()
      || self.screens[screen]
        .front()
        .is_some_and(|front| front != card)
    {
      return;
    }
    let window = self.screens[screen].window_at(card, point);
    if let Some(workspace) = self.workspace_name(screen, card) {
      self.select(
        Selection {
          screen,
          workspace,
          window,
        },
        true,
      );
    }
  }

  /// Takes `hovered`'s card as the one under the cursor, leaning it
  /// toward its point and every other straight, and moves the cards a
  /// hovered state moves.
  fn lean(&mut self, hovered: Option<(usize, usize, (f32, f32))>) {
    let lean = self
      .frame
      .as_ref()
      .map_or(0.0, |frame| frame.style.cards.clamped_lean());
    let mut moved = Vec::new();
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let on_it = hovered
        .filter(|(screen, ..)| *screen == index)
        .map(|(_, card, point)| (card, point));
      if screen.set_hovered(on_it.map(|(card, _)| card)) {
        moved.push(index);
      }
      if let Err(err) = screen.lean(on_it, lean) {
        tracing::debug!("Failed to lean a card: {err}");
      }
    }
    self.restate(&moved);
  }

  /// Goes to what was clicked at `point` on `screen`: a window, a card, or
  /// back to the desktop off every card (a dock stays open). A card beside
  /// the one in front, in layouts with one, is brought to the front
  /// instead.
  fn click(&mut self, screen: usize, point: (f32, f32)) {
    let Some(card) =
      self.screens.get(screen).and_then(|s| s.card_at(point))
    else {
      // A dock stays open until toggled.
      if !self.is_dock() {
        self.finish(OverviewAction::Cancel);
      }
      return;
    };
    if self.screens[screen]
      .front()
      .is_some_and(|front| front != card)
    {
      if let Some(workspace) = self.workspace_name(screen, card) {
        let selection = Selection {
          screen,
          workspace,
          window: None,
        };
        self.select(selection, true);
      }
      return;
    }
    let window = self.screens[screen].window_at(card, point);
    if let Some(workspace) = self.workspace_name(screen, card) {
      self.select(
        Selection {
          screen,
          workspace,
          window,
        },
        false,
      );
      self.go();
    }
  }

  /// Goes to the selection: its window, or its workspace.
  fn go(&mut self) {
    let Some(selection) = self.selection.clone() else {
      return;
    };
    let Some(monitor) = self.monitor(selection.screen) else {
      return;
    };
    self.finish(match selection.window {
      Some(hwnd) => OverviewAction::FocusWindow { hwnd, monitor },
      None => OverviewAction::FocusWorkspace {
        name: selection.workspace,
        monitor,
      },
    });
  }

  /// Switches to workspace `name`, on the screen it has a card on.
  fn go_to_workspace(&mut self, name: String) {
    if let Some(monitor) = self.monitor_for(&name) {
      self.finish(OverviewAction::FocusWorkspace { name, monitor });
    }
  }

  /// Moves the picked window to workspace `name`, keeping the overview
  /// open.
  fn move_picked_to(&mut self, name: String) {
    let (Some(hwnd), Some(monitor)) =
      (self.picked_window(), self.monitor_for(&name))
    else {
      return;
    };
    self.send(OverviewAction::MoveWindow {
      hwnd,
      workspace: name,
      monitor,
    });
  }

  /// The cards of `screen` the keys step through, in order: a search's
  /// gathered hits, else every one.
  fn steppable(&self, screen: usize) -> Vec<usize> {
    if let Some(cards) =
      self.screens.get(screen).and_then(Screen::gathered_cards)
    {
      return cards.to_vec();
    }
    let count = self
      .frame
      .as_ref()
      .and_then(|frame| frame.screens.get(screen))
      .map_or(0, |screen| screen.workspaces.len());
    (0..count).collect()
  }

  /// Selects the card beside the selected one in `direction`, or past a
  /// screen's left or right edge, the nearest of the screen beside it.
  /// Where windows are spread, goes through them on the way.
  fn move_selection(&mut self, direction: Direction) {
    let Some(selection) = &self.selection else {
      return;
    };
    let from = selection.screen;
    let columns_of =
      |screen: usize| self.screens.get(screen).map_or(1, Screen::columns);
    let cards = self.steppable(from);
    let index = self.card_index(from, &selection.workspace).unwrap_or(0);
    let window_beside = |screen: usize, card: usize, window| {
      let screen = self.screens.get(screen)?;
      screen.window_beside(card, window, direction)
    };
    if let Some(window) = window_beside(from, index, selection.window) {
      let selection = Selection {
        window: Some(window),
        ..selection.clone()
      };
      self.select(selection, true);
      return;
    }
    let at = cards.iter().position(|&card| card == index).unwrap_or(0);
    let columns = columns_of(from);
    let stepped = step_in_grid(at, cards.len(), columns, direction);

    let beside = match direction {
      Direction::Left if stepped == at => from.checked_sub(1),
      Direction::Right if stepped == at => {
        Some(from + 1).filter(|screen| *screen < self.screens.len())
      }
      _ => None,
    };
    let (screen, card) = match beside {
      Some(screen) => {
        let cards = self.steppable(screen);
        let (count, columns) = (cards.len(), columns_of(screen).max(1));
        let row = (at / columns).min(count.saturating_sub(1) / columns);
        let at = match direction {
          Direction::Left => {
            (row * columns + columns - 1).min(count.saturating_sub(1))
          }
          _ => row * columns,
        };
        (screen, cards.get(at).copied())
      }
      None => (from, cards.get(stepped).copied()),
    };
    // At the last card, the last window stays selected.
    if (screen, card) == (from, Some(index)) {
      return;
    }

    let window = card.and_then(|card| window_beside(screen, card, None));
    if let Some(workspace) =
      card.and_then(|card| self.workspace_name(screen, card))
    {
      self.select(
        Selection {
          screen,
          workspace,
          window,
        },
        true,
      );
    }
  }

  /// Selects the card `to` gives for the selected one's place among the
  /// cards the keys step through on its screen, and their count.
  fn step_card(&mut self, to: impl Fn(usize, usize) -> usize) {
    let Some(selection) = &self.selection else {
      return;
    };
    let screen = selection.screen;
    let cards = self.steppable(screen);
    if cards.is_empty() {
      return;
    }
    let index = self.card_index(screen, &selection.workspace).unwrap_or(0);
    let at = cards.iter().position(|&card| card == index).unwrap_or(0);
    let card = cards.get(to(at, cards.len())).copied();
    if let Some(workspace) =
      card.and_then(|card| self.workspace_name(screen, card))
    {
      self.select(
        Selection {
          screen,
          workspace,
          window: None,
        },
        true,
      );
    }
  }

  fn card_index(&self, screen: usize, name: &str) -> Option<usize> {
    self
      .frame
      .as_ref()?
      .screens
      .get(screen)?
      .workspaces
      .iter()
      .position(|workspace| workspace.name == name)
  }

  pub(super) fn workspace_name(
    &self,
    screen: usize,
    card: usize,
  ) -> Option<String> {
    let frame = self.frame.as_ref()?;
    let workspace = frame.screens.get(screen)?.workspaces.get(card)?;
    Some(workspace.name.clone())
  }

  /// ID of the monitor of screen `screen`.
  fn monitor(&self, screen: usize) -> Option<u128> {
    Some(self.frame.as_ref()?.screens.get(screen)?.id)
  }

  /// The monitor workspace `name` is picked on: the selection's screen if
  /// it has a card there, else the first that has one, else the
  /// selection's (where an inactive workspace is activated).
  fn monitor_for(&self, name: &str) -> Option<u128> {
    let frame = self.frame.as_ref()?;
    let selected = self.selection.as_ref().map_or(0, |s| s.screen);
    let has_card = |index: usize| self.card_index(index, name).is_some();
    let screen = if has_card(selected) {
      selected
    } else {
      (0..frame.screens.len())
        .find(|index| has_card(*index))
        .unwrap_or(selected)
    };
    self.monitor(screen)
  }

  /// Name of the special workspace, if it has a card.
  fn special_workspace(&self) -> Option<String> {
    self
      .frame
      .as_ref()?
      .screens
      .iter()
      .flat_map(|screen| &screen.workspaces)
      .find(|workspace| workspace.is_special)
      .map(|workspace| workspace.name.clone())
  }
}

/// The point in `lparam` of a mouse message, in the window's pixels.
fn client_point(lparam: LPARAM) -> (f32, f32) {
  // The low and high words are signed: negative off the window's
  // top-left, e.g. while the mouse is captured.
  #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
  let (x, y) = (
    (lparam.0 as u16).cast_signed(),
    ((lparam.0 >> 16) as u16).cast_signed(),
  );
  (f32::from(x), f32::from(y))
}
