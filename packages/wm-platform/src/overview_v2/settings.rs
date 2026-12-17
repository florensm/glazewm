//! The `F2` settings panel's keys and clicks. The WM fills the panel and
//! carries out each change, so the open overview shows it at once.

use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_BACK, VK_DOWN, VK_ESCAPE, VK_F2, VK_LEFT, VK_RETURN,
  VK_RIGHT, VK_UP,
};

use super::Overview;
use crate::{
  overview::settings::{SettingsFocus, SettingsPart},
  OverviewAction, OverviewSettingsAction,
};

impl Overview {
  /// Whether the WM shows the settings panel.
  pub(super) fn is_settings_open(&self) -> bool {
    self
      .frame
      .as_ref()
      .is_some_and(|frame| frame.settings.is_some())
  }

  /// Shows the panel as the frame has it on the screen with the
  /// keyboard, and hides it on the rest.
  pub(super) fn refresh_settings(&mut self) {
    let Some(frame) = &self.frame else {
      return;
    };
    let focus = frame.settings.as_ref().map(|settings| SettingsFocus {
      selected: self
        .settings_row
        .min(settings.row_count().saturating_sub(1)),
      settings: settings.clone(),
    });
    let style = frame.style.clone();
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let shown = focus.as_ref().filter(|_| index == self.keyboard);
      if let Err(err) = screen.show_settings(shown, &style) {
        tracing::warn!("Failed to show the settings panel: {err}");
      }
    }
  }

  /// Takes in `key`: opens the panel on `F2`, and while it is open, every
  /// key is its. Returns whether it took the key.
  pub(super) fn on_settings_key(&mut self, key: VIRTUAL_KEY) -> bool {
    if !self.is_settings_open() {
      if key == VK_F2 {
        self.send(OverviewAction::Settings(
          OverviewSettingsAction::Show { layout: 0 },
        ));
        return true;
      }
      return false;
    }

    match key {
      VK_ESCAPE | VK_F2 => {
        self.send(OverviewAction::Settings(OverviewSettingsAction::Close));
      }
      VK_UP => self.move_settings_row(-1),
      VK_DOWN => self.move_settings_row(1),
      VK_LEFT => self.step_setting(-1),
      VK_RIGHT => self.step_setting(1),
      VK_RETURN => {
        self.send(OverviewAction::Settings(OverviewSettingsAction::Save));
      }
      VK_BACK => {
        if let Some(id) = self.selected_setting() {
          self.send(OverviewAction::Settings(
            OverviewSettingsAction::Revert(id),
          ));
        }
      }
      _ => {}
    }
    true
  }

  /// Takes in a click at `point` on screen `screen`. Returns whether it
  /// was on the panel.
  pub(super) fn on_settings_click(
    &mut self,
    screen: usize,
    point: (f32, f32),
  ) -> bool {
    let Some(part) = self
      .screens
      .get(screen)
      .and_then(|on| on.settings_at(point))
    else {
      return false;
    };
    match part {
      SettingsPart::Row(row) => {
        self.settings_row = row;
        self.refresh_settings();
      }
      SettingsPart::Arrow(is_after) => {
        self.step_setting(if is_after { 1 } else { -1 });
      }
      SettingsPart::Panel => {}
    }
    true
  }

  /// Moves the panel's selection `by` rows.
  pub(super) fn move_settings_row(&mut self, by: isize) {
    let count = self
      .frame
      .as_ref()
      .and_then(|frame| frame.settings.as_ref())
      .map_or(0, |settings| settings.row_count());
    self.settings_row = self
      .settings_row
      .saturating_add_signed(by)
      .min(count.saturating_sub(1));
    self.refresh_settings();
  }

  /// Steps the selected setting `steps` values on.
  fn step_setting(&mut self, steps: i32) {
    if let Some(id) = self.selected_setting() {
      self.send(OverviewAction::Settings(OverviewSettingsAction::Step {
        id,
        steps,
      }));
    }
  }

  fn selected_setting(&self) -> Option<crate::OverviewSettingId> {
    let settings = self.frame.as_ref()?.settings.as_ref()?;
    settings.row(self.settings_row).map(|row| row.id)
  }
}
