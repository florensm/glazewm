//! The window overview: a screen per monitor, with a card per workspace
//! of that monitor showing its windows live where they sit, to switch to
//! a workspace or window, or move windows between workspaces.
//!
//! The overview is drawn and driven on a thread of its own, by
//! `NativeOverview`; the WM decides what it shows and carries out what
//! is picked.
//!
//! `frame` builds what it shows from the WM's state, `actions` carries
//! out what is picked in it, `hot_corner` opens it from a corner of a
//! monitor, and `settings` changes its settings from its settings panel.
//!
//! A preset with `dock` set is shown as a dock instead: on a native
//! overview of its own, in a strip along an edge of each monitor that the
//! windows tile beside, open while the WM runs as ever.

mod actions;
mod frame;
mod hot_corner;
mod settings;

use std::time::Instant;

use anyhow::Context;
use frame::overview_frame;
use hot_corner::CornerVisit;
pub use hot_corner::{check_hot_corner, process_hot_corner};
use settings::SettingsSession;
use tokio::sync::mpsc;
use wm_common::InvokeCommand;
use wm_platform::{
  Color, NativeOverview, OverviewAction, OverviewInput, OverviewPick,
  OverviewSettingsAction,
};

use crate::{user_config::UserConfig, wm_state::WmState};

/// The WM's side of the overview.
pub struct Overview {
  /// Created on first open.
  native: Option<NativeOverview>,

  /// What is shown, while open.
  open: Option<OpenOverview>,

  /// What was shown, from its close until the next sync hides it.
  closing: Option<OpenOverview>,

  /// Whether the native overview is on screen: from its open until it
  /// says it hid, which can be a zoom after its close.
  is_shown: bool,

  /// What is picked in the open overview, which the WM focuses before
  /// running a keybinding of its own. `None` while it is the focus.
  pick: Option<OverviewPick>,

  /// The cursor's visit to the hot corner, which opens the overview once
  /// per visit.
  hot_corner: CornerVisit,

  /// Where the native overview sends user actions, with their session.
  action_tx: mpsc::UnboundedSender<(u64, OverviewAction)>,

  /// The settings panel, and changes made in it not yet saved.
  settings: SettingsSession,

  /// The overview docked beside the windows, apart from this one.
  dock: Dock,
}

/// An overview docked along an edge of each monitor, which the windows
/// tile beside: it takes no keyboard, and stays open as things are
/// picked in it.
#[derive(Default)]
struct Dock {
  /// Created on first open.
  native: Option<NativeOverview>,

  /// What is shown, while docked.
  open: Option<OpenOverview>,

  /// What was shown, from its close until the next sync hides it.
  closing: Option<OpenOverview>,
}

/// What an open overview shows: its preset, and its colors, resolved
/// once per open since they can be read from a file.
struct OpenOverview {
  /// Name of the preset of `overview.presets` it shows; `None` for the
  /// overview's own settings.
  preset: Option<String>,

  accent: Color,
}

impl OpenOverview {
  fn resolve(config: &UserConfig, preset: Option<String>) -> Self {
    let overview = config.value.overview.preset(preset.as_deref());
    Self {
      preset,
      accent: overview
        .look
        .colors
        .accent
        .as_ref()
        .unwrap_or(
          &config.value.window_effects.focused_window.border.color,
        )
        .resolve(),
    }
  }
}

impl Overview {
  pub fn new(
    action_tx: mpsc::UnboundedSender<(u64, OverviewAction)>,
  ) -> Self {
    Self {
      native: None,
      open: None,
      closing: None,
      is_shown: false,
      pick: None,
      hot_corner: CornerVisit::Away,
      action_tx,
      settings: SettingsSession::default(),
      dock: Dock::default(),
    }
  }

  pub fn is_open(&self) -> bool {
    self.open.is_some()
  }

  /// Whether the overview is on screen, which it still is for a moment
  /// after its close, zooming into the pick.
  pub fn is_shown(&self) -> bool {
    self.is_shown
  }

  /// When the cursor resting in the hot corner opens the overview, while
  /// it does.
  pub fn hot_corner_deadline(&self) -> Option<Instant> {
    match self.hot_corner {
      CornerVisit::Resting(due) => Some(due),
      CornerVisit::Away | CornerVisit::Spent => None,
    }
  }

  /// Takes in that the native overview of `session` hid. Returns whether
  /// that was the one on screen.
  pub fn mark_hidden(&mut self, session: u64) -> bool {
    let is_latest = self
      .native
      .as_ref()
      .is_some_and(|native| native.session() == session);

    is_latest && std::mem::take(&mut self.is_shown)
  }

  /// Session of the open dock, which its actions carry.
  pub fn dock_session(&self) -> Option<u64> {
    self
      .dock
      .open
      .as_ref()
      .and(self.dock.native.as_ref())
      .map(NativeOverview::session)
  }

  /// Session of the open overview, which its actions carry.
  pub fn open_session(&self) -> Option<u64> {
    self
      .open
      .as_ref()
      .and(self.native.as_ref())
      .map(NativeOverview::session)
  }

  /// Hands the open overview `input` to act on. Returns whether it could.
  ///
  /// If the overview's thread is gone, it is marked closed and hidden, so
  /// keybindings go to the WM again rather than nowhere.
  pub fn input(&mut self, input: OverviewInput) -> bool {
    let is_delivered = self.is_open()
      && self
        .native
        .as_ref()
        .is_some_and(|native| native.input(input));

    if !is_delivered {
      tracing::warn!("The overview took no input; marking it closed.");
      self.close();
      self.is_shown = false;
    }
    is_delivered
  }

  /// Has the open overview's selection follow the WM's focus, as the
  /// frames already sent have it: e.g. after a keybinding ran on its pick.
  pub fn follow_focus(&mut self) {
    if self.is_open() {
      self.input(OverviewInput::FollowFocus);
    }
  }

  /// Marks the overview closed.
  ///
  /// The native overview stays up until the next [`sync_overview`] (or
  /// until its zoom into the picked workspace ends), so it only hides
  /// once focus has moved on; hiding the foreground window first would
  /// let the OS pick the next one.
  pub fn close(&mut self) {
    self.closing = self.open.take();
    self.settings.close();
  }

  /// Carries out what was done in the settings panel, on the settings the
  /// open overview is drawn from.
  pub fn act_on_settings(
    &mut self,
    action: OverviewSettingsAction,
    config: &mut UserConfig,
  ) {
    let Some(open) = &self.open else {
      return;
    };
    let mut preset = open.preset.clone();
    let is_changed = self.settings.act(action, config, &mut preset);

    // Its colors can be set as ones it resolves, e.g. `"accent"`.
    if is_changed {
      self.open = Some(OpenOverview::resolve(config, preset));
    }
  }

  /// Shows preset `name` in the open overview, unless the settings panel
  /// has changes to it not saved.
  fn show_preset(&mut self, name: Option<String>, config: &UserConfig) {
    let preset =
      self.open.as_ref().and_then(|open| open.preset.as_deref());
    if self.settings.has_changes(&config.value.overview, preset) {
      tracing::warn!(
        "Not switching the overview's preset: save or revert the settings \
         panel's changes first."
      );
      return;
    }
    self.open = Some(OpenOverview::resolve(config, name));
  }

  /// Takes in that the config was loaded again, which drops changes made
  /// in the settings panel and not saved.
  pub fn forget_setting_changes(&mut self) {
    self.settings.forget_changes();
  }

  /// The native overview, created on first use.
  fn native(&mut self) -> anyhow::Result<&mut NativeOverview> {
    if self.native.is_none() {
      self.native = Some(create_native(&self.action_tx)?);
    }

    self.native.as_mut().context("No native overview.")
  }

  /// The dock's native overview, created on first use.
  fn dock_native(&mut self) -> anyhow::Result<&mut NativeOverview> {
    if self.dock.native.is_none() {
      self.dock.native = Some(create_native(&self.action_tx)?);
    }

    self.dock.native.as_mut().context("No native dock.")
  }
}

/// A native overview sending its actions to `action_tx`.
fn create_native(
  action_tx: &mpsc::UnboundedSender<(u64, OverviewAction)>,
) -> anyhow::Result<NativeOverview> {
  let action_tx = action_tx.clone();
  let on_action = Box::new(move |session, action| {
    if let Err(err) = action_tx.send((session, action)) {
      tracing::warn!("Failed to send overview action: {err}");
    }
  });

  Ok(NativeOverview::create(on_action)?)
}

/// Where a keybinding pressed while the overview is open goes.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyRoute {
  /// To the WM, which runs its commands as ever.
  Wm,

  /// To the WM, on what is picked in the overview: it focuses that first,
  /// and the overview's selection then follows its focus.
  WmOnPick,

  /// To the overview, which does this to its selection.
  Overview(OverviewInput),

  /// Nowhere.
  Dropped,
}

/// Routes a keybinding running `commands` while the overview is open.
///
/// Its commands act on the windows behind the overview, which shows them
/// change: on what is picked there, which the WM focuses first. Those
/// switching or moving to a workspace, and `close`, act on the overview's
/// selection itself instead, as its own keys do: e.g. picking the
/// workspace and closing the overview, or puffing the window away.
///
/// Enabling a binding mode is dropped: its keybindings are often on bare
/// keys (`h`, `escape`), which the hook would then take from the
/// overview's search and its own `Escape`.
pub fn route_keybinding(commands: &[InvokeCommand]) -> KeyRoute {
  let is_the_wms = |command: &InvokeCommand| {
    matches!(
      command,
      InvokeCommand::ToggleOverview { .. }
        | InvokeCommand::ShellExec { .. }
        | InvokeCommand::WmDisableBindingMode { .. }
        | InvokeCommand::WmExit
        | InvokeCommand::WmRedraw
        | InvokeCommand::WmReloadConfig
        | InvokeCommand::WmTogglePause
    )
  };

  if commands.iter().any(is_the_wms) {
    return KeyRoute::Wm;
  }

  // The first that means something there, e.g. the `move` of a binding
  // that moves a window to a workspace and follows it.
  if let Some(input) = commands.iter().find_map(overview_input) {
    return KeyRoute::Overview(input);
  }

  let enables_binding_mode = commands.iter().any(|command| {
    matches!(command, InvokeCommand::WmEnableBindingMode { .. })
  });
  if enables_binding_mode {
    KeyRoute::Dropped
  } else {
    KeyRoute::WmOnPick
  }
}

/// What `command` does in the overview, if anything.
fn overview_input(command: &InvokeCommand) -> Option<OverviewInput> {
  match command {
    InvokeCommand::Close => Some(OverviewInput::CloseWindow),
    InvokeCommand::Focus(focus) => {
      if let Some(name) = &focus.workspace {
        Some(OverviewInput::FocusWorkspace(name.clone()))
      } else if focus.special_workspace {
        Some(OverviewInput::FocusSpecialWorkspace)
      } else if focus.next_workspace
        || focus.next_active_workspace
        || focus.next_active_workspace_on_monitor
      {
        Some(OverviewInput::NextWorkspace)
      } else if focus.prev_workspace
        || focus.prev_active_workspace
        || focus.prev_active_workspace_on_monitor
      {
        Some(OverviewInput::PreviousWorkspace)
      } else {
        None
      }
    }
    InvokeCommand::Move(to) => {
      if let Some(name) = &to.workspace {
        Some(OverviewInput::MoveToWorkspace(name.clone()))
      } else if to.special_workspace {
        Some(OverviewInput::MoveToSpecialWorkspace)
      } else {
        None
      }
    }
    _ => None,
  }
}

/// Opens the overview on every monitor, with the keyboard on the focused
/// one; while open, closes it, giving focus back to the focused window.
/// Docks or undocks it instead for a preset with `dock` set.
pub fn toggle_overview(
  state: &mut WmState,
  config: &UserConfig,
  preset: Option<&str>,
) -> anyhow::Result<()> {
  let overview = &config.value.overview;
  if let Some(name) = preset {
    if !overview.resolved_presets.contains_key(name) {
      anyhow::bail!("No overview preset `{name}` in `overview.presets`.");
    }
  }

  let name = preset
    .map(str::to_string)
    .or_else(|| overview.preset.clone());
  if overview.preset(name.as_deref()).dock.is_some() {
    return toggle_dock(state, config, name);
  }

  if let Some(open) = &state.overview.open {
    // Named another preset than it shows: shows that one instead.
    if preset.is_some_and(|name| open.preset.as_deref() != Some(name)) {
      state
        .overview
        .show_preset(preset.map(str::to_string), config);
      sync_overview(state, config);
    } else if let Some(native) = &state.overview.native {
      native.toggle();
    }
    return Ok(());
  }

  let open = OpenOverview::resolve(config, name);
  let frame = overview_frame(state, &open, config);
  if frame.screens.is_empty() {
    anyhow::bail!("No monitors to show the overview on.");
  }

  state.overview.native()?.open(frame);
  state.overview.open = Some(open);
  state.overview.closing = None;
  state.overview.is_shown = true;
  state.overview.pick = None;
  Ok(())
}

/// Docks preset `name`'s overview beside the windows; while docked,
/// undocks it, or docks `name` in its place if it shows another preset.
fn toggle_dock(
  state: &mut WmState,
  config: &UserConfig,
  name: Option<String>,
) -> anyhow::Result<()> {
  let dock = &mut state.overview.dock;
  match &dock.open {
    Some(open) if open.preset == name => {
      dock.closing = dock.open.take();
    }
    Some(_) => dock.open = Some(OpenOverview::resolve(config, name)),
    None => {
      let open = OpenOverview::resolve(config, name);
      dock.open = Some(open);
      // Reserved first, so its cards show the windows where they go.
      reserve_dock(state, config);

      let shown = state.overview.dock.open.as_ref();
      let frame = shown.map(|open| overview_frame(state, open, config));
      let Some(frame) = frame.filter(|frame| !frame.screens.is_empty())
      else {
        state.overview.dock.open = None;
        reserve_dock(state, config);
        anyhow::bail!("No monitors to dock the overview on.");
      };
      if let Err(err) = state
        .overview
        .dock_native()
        .map(|native| native.open(frame))
      {
        state.overview.dock.open = None;
        reserve_dock(state, config);
        return Err(err);
      }
      state.overview.dock.closing = None;
      return Ok(());
    }
  }

  reserve_dock(state, config);
  Ok(())
}

/// Takes each monitor's strip for the dock while it is open, or gives it
/// back to the windows, laying out the monitors where that changed.
///
/// Called as the dock opens or closes, and as monitors or the config
/// change.
pub fn reserve_dock(state: &mut WmState, config: &UserConfig) {
  let open = state.overview.dock.open.as_ref();
  let dock = open.and_then(|open| {
    config.value.overview.preset(open.preset.as_deref()).dock
  });

  let mut is_changed = false;
  for monitor in state.monitors() {
    if monitor.set_dock(dock) {
      is_changed = true;
      state.pending_sync.queue_container_to_redraw(monitor);
    }
  }
  if is_changed {
    crate::animation::peek_view::retain_monitor_surfaces(state);
  }
}

/// Takes in that the config was loaded again: the dock shows its preset
/// as loaded, or undocks if that is gone or no longer docks.
pub fn reload_dock(state: &mut WmState, config: &UserConfig) {
  let overview = &config.value.overview;
  let dock = &mut state.overview.dock;
  if let Some(open) = &dock.open {
    let preset = open.preset.clone();
    let is_kept = preset
      .as_ref()
      .is_none_or(|name| overview.resolved_presets.contains_key(name))
      && overview.preset(preset.as_deref()).dock.is_some();
    if is_kept {
      dock.open = Some(OpenOverview::resolve(config, preset));
    } else {
      dock.closing = dock.open.take();
    }
  }
  reserve_dock(state, config);
}

/// Brings the native overview in line with the WM's state: hides it once
/// closed, and shows workspaces and windows as they change while open.
/// The dock alike.
///
/// Called at the end of a platform sync, after focus has been synced.
pub fn sync_overview(state: &mut WmState, config: &UserConfig) {
  sync_dock(state, config);

  let is_open = state.overview.open.is_some();
  let shown = state
    .overview
    .open
    .as_ref()
    .or(state.overview.closing.as_ref());

  // `None` once hidden, or once every monitor is gone.
  let frame = shown
    .map(|shown| overview_frame(state, shown, config))
    .filter(|frame| !frame.screens.is_empty());

  let overview = &mut state.overview;
  overview.closing = None;

  let Some(native) = &mut overview.native else {
    overview.open = None;
    return;
  };

  match frame {
    Some(frame) if is_open => native.update(frame),
    // Its zoom into the picked workspace lands on what the pick brought
    // on screen.
    Some(frame) => {
      tracing::debug!("Hiding the overview on the pick's frame.");
      native.hide_on(frame);
    }
    None => {
      overview.open = None;
      native.hide();
    }
  }
}

/// Brings the dock in line with the WM's state: hides it once undocked,
/// and shows workspaces and windows as they change while docked.
fn sync_dock(state: &mut WmState, config: &UserConfig) {
  let dock = &state.overview.dock;
  let is_open = dock.open.is_some();
  let frame = dock
    .open
    .as_ref()
    .or(dock.closing.as_ref())
    .map(|shown| overview_frame(state, shown, config))
    .filter(|frame| !frame.screens.is_empty());

  let dock = &mut state.overview.dock;
  dock.closing = None;
  let Some(native) = &mut dock.native else {
    dock.open = None;
    return;
  };

  match frame {
    Some(frame) if is_open => native.update(frame),
    Some(frame) => native.hide_on(frame),
    None => {
      dock.open = None;
      native.hide();
    }
  }
}

#[cfg(test)]
mod tests {
  use clap::Parser;
  use wm_common::InvokeCommand;
  use wm_platform::OverviewInput;

  use super::{route_keybinding, KeyRoute};

  /// Where a keybinding running `commands`, as written in a config, goes
  /// while the overview is open.
  fn route(commands: &[&str]) -> KeyRoute {
    let commands = commands
      .iter()
      .map(|command| {
        let args = std::iter::once("").chain(command.split_whitespace());
        InvokeCommand::try_parse_from(args).expect("a command")
      })
      .collect::<Vec<_>>();

    route_keybinding(&commands)
  }

  #[test]
  fn window_keybindings_run_on_the_overview_pick() {
    for command in [
      "focus --direction left",
      "move --direction right",
      "resize --width +2%",
      "toggle-floating",
      "toggle-tiling-direction",
      "focus --recent-workspace",
      "move --next-active-workspace",
      "move-workspace --direction left",
      "center-column",
    ] {
      assert_eq!(route(&[command]), KeyRoute::WmOnPick, "{command}");
    }
  }

  #[test]
  fn workspace_keybindings_act_on_the_overview_selection() {
    let named = |name: &str| name.to_string();

    for (commands, input) in [
      (
        vec!["focus --workspace 3"],
        OverviewInput::FocusWorkspace(named("3")),
      ),
      // Moving a window and following it only moves it there.
      (
        vec!["move --workspace 3", "focus --workspace 3"],
        OverviewInput::MoveToWorkspace(named("3")),
      ),
      (
        vec!["focus --special-workspace"],
        OverviewInput::FocusSpecialWorkspace,
      ),
      (
        vec!["move --special-workspace"],
        OverviewInput::MoveToSpecialWorkspace,
      ),
      (
        vec!["focus --next-active-workspace"],
        OverviewInput::NextWorkspace,
      ),
      (
        vec!["focus --prev-workspace"],
        OverviewInput::PreviousWorkspace,
      ),
      (vec!["close"], OverviewInput::CloseWindow),
    ] {
      assert_eq!(
        route(&commands),
        KeyRoute::Overview(input),
        "{commands:?}"
      );
    }
  }

  #[test]
  fn binding_modes_are_not_entered() {
    assert_eq!(
      route(&["wm-enable-binding-mode --name resize"]),
      KeyRoute::Dropped
    );
  }

  #[test]
  fn keybindings_on_the_wm_itself_still_run() {
    for command in [
      "toggle-overview",
      "wm-exit",
      "wm-reload-config",
      "wm-toggle-pause",
      "wm-disable-binding-mode --name resize",
      "shell-exec cmd",
    ] {
      assert_eq!(route(&[command]), KeyRoute::Wm, "{command}");
    }

    // Whatever else they run.
    assert_eq!(
      route(&["focus --direction left", "wm-redraw"]),
      KeyRoute::Wm
    );
  }
}
