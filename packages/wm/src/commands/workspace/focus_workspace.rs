use anyhow::Context;
use tracing::info;
use wm_common::{WindowState, WorkspaceSwitchStyle};

use super::activate_workspace;
use crate::{
  commands::{
    container::set_focused_descendant,
    workspace::deactivate_unused_workspace,
  },
  layout::scrolling::shows_real_window,
  models::{
    is_inactive_stack_child, WindowContainer, Workspace, WorkspaceTarget,
  },
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Focuses a workspace by a given target.
///
/// This target can be a workspace name, the most recently focused
/// workspace, the next workspace, the previous workspace, or the workspace
/// in a given direction from the currently focused workspace.
///
/// The workspace will be activated if it isn't already active.
pub fn focus_workspace(
  target: WorkspaceTarget,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  focus(target, false, state, config)
}

/// Focuses a workspace as [`focus_workspace`] does, for a command: with
/// the `overview` switch style, the switch plays through the overview.
pub fn focus_workspace_by_command(
  target: WorkspaceTarget,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  focus(target, true, state, config)
}

/// Focuses `target`, the switch playing through the overview if
/// `may_pass` and its style says so: not for a switch an app's focus
/// made, which the overview taking the foreground would fight.
#[allow(clippy::too_many_lines)]
fn focus(
  target: WorkspaceTarget,
  may_pass: bool,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focused_workspace = state
    .focused_container()
    .and_then(|focused| focused.workspace())
    .context("No workspace is currently focused.")?;

  let (target_workspace_name, target_workspace) =
    state.workspace_by_target(&focused_workspace, target, config)?;

  // Retrieve or activate the target workspace by its name.
  let target_workspace = match target_workspace {
    Some(_) => anyhow::Ok(target_workspace),
    _ => match target_workspace_name {
      Some(name) => {
        activate_workspace(Some(&name), None, state, config)?;

        Ok(state.workspace_by_name(&name))
      }
      _ => Ok(None),
    },
  }?;

  if let Some(target_workspace) = target_workspace {
    if may_pass
      && passes_through_overview(&target_workspace, state, config)?
    {
      return Ok(());
    }

    info!("Focusing workspace: {target_workspace}");

    // Get the currently displayed workspace on the same monitor that the
    // workspace to focus is on.
    let displayed_workspace = target_workspace
      .monitor()
      .and_then(|monitor| monitor.displayed_workspace())
      .context("No workspace is currently displayed.")?;

    // Set focus to whichever window last had focus in workspace. If the
    // workspace has no windows, then set focus to the workspace itself.
    let container_to_focus = target_workspace
      .descendant_focus_order()
      .next()
      .unwrap_or_else(|| target_workspace.clone().into());

    set_focused_descendant(&container_to_focus, None);
    state.pending_sync.queue_focus_change();

    // Only set up the workspace-switch slide animation when the target
    // workspace differs from what is currently displayed on its monitor.
    // For cross-monitor focus switches (e.g. focusing workspace 8 which is
    // already displayed on monitor 2), `target == displayed`, so no
    // workspace layout change occurs on the target monitor and no slide
    // should play.
    if target_workspace.id() != displayed_workspace.id() {
      // Derive slide direction before queuing redraws so `platform_sync`
      // can build per-window surrogates with the correct direction. It
      // is relative to the workspace sliding out on the same monitor.
      let direction = workspace_switch_direction(
        &target_workspace.config().name,
        &displayed_workspace.config().name,
        config,
      );
      let is_special =
        target_workspace.is_special() || displayed_workspace.is_special();
      state.pending_sync.set_workspace_switch_direction(
        direction,
        config.value.animations.switch_axis(is_special),
        is_special,
      );

      // Mark windows on the incoming workspace to slide in.
      for window in target_workspace
        .descendants()
        .filter_map(|c| c.as_window_container().ok())
        .filter(is_switch_animated)
      {
        state
          .pending_sync
          .setup_workspace_switch_incoming(window.id());
      }

      // Cancel in-flight animations for outgoing windows and mark them
      // for the outgoing surrogate slide-out.
      for window in displayed_workspace
        .descendants()
        .filter_map(|c| c.as_window_container().ok())
        .filter(is_switch_animated)
      {
        state.animation_manager.remove_animation(&window.id());
        state
          .pending_sync
          .setup_workspace_switch_outgoing(window.id());
      }
    }

    // Display the workspace to switch focus to.
    state
      .pending_sync
      .queue_container_to_redraw(displayed_workspace)
      .queue_container_to_redraw(target_workspace);

    deactivate_unused_workspace(state.workspaces(), state)?;

    // Save the focused workspace as recent, unless it's the special one.
    if !focused_workspace.is_special() {
      state.recent_workspace_name = Some(focused_workspace.config().name);
    }

    if config.value.general.cursor_jump.on_workspace_switch {
      state.pending_sync.queue_cursor_jump();
    }
  }

  Ok(())
}

/// Plays the switch to `target` through the overview, for the `overview`
/// style: the overview's pick of it then makes the switch. Returns
/// whether it does; a switch it can't play goes on as a cut.
fn passes_through_overview(
  target: &Workspace,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<bool> {
  let Some(displayed) = target
    .monitor()
    .and_then(|monitor| monitor.displayed_workspace())
  else {
    return Ok(false);
  };
  let switch = config
    .value
    .animations
    .switch_for(target.is_special() || displayed.is_special());

  // Not for the overview's own pick, which switches under it.
  if !switch.enabled
    || switch.style != WorkspaceSwitchStyle::Overview
    || target.id() == displayed.id()
    || state.pending_sync.animations_suppressed()
  {
    return Ok(false);
  }

  let name = target.config().name;
  let is_passing = crate::overview::pass_to_workspace(
    state,
    config,
    &name,
    switch.overview_preset.as_deref(),
  )?;
  if !is_passing {
    tracing::debug!("Switching to {name} without the overview.");
  }
  Ok(is_passing)
}

/// Returns `+1` if `target_name` comes after `displayed_name` in the
/// workspaces' order on a monitor, `-1` if before, `0` for the same one.
///
/// Used to derive the slide direction for the workspace-switch animation,
/// so dynamic and special workspaces slide in from where they sit too.
fn workspace_switch_direction(
  target_name: &str,
  displayed_name: &str,
  config: &UserConfig,
) -> i32 {
  config.compare_workspaces(target_name, displayed_name) as i32
}

/// Whether `window` takes part in the workspace-switch animation.
///
/// Minimized windows and windows the layout hides (inactive stack tabs,
/// columns scrolled off screen) have no visible content to animate, and
/// snapshotting them causes flicker.
fn is_switch_animated(window: &WindowContainer) -> bool {
  let shows_real_window = shows_real_window(&window.as_container());

  slides_with_switch(
    window.state() == WindowState::Minimized,
    is_inactive_stack_child(window),
    shows_real_window,
    !shows_real_window && is_on_screen(window),
  )
}

/// Whether a window slides with the switch: one shown by its real window,
/// unless minimized or an inactive stack tab, or one whose resting peek
/// shows part of it.
#[allow(clippy::fn_params_excessive_bools)]
fn slides_with_switch(
  is_minimized: bool,
  is_inactive_tab: bool,
  shows_real_window: bool,
  has_part_on_screen: bool,
) -> bool {
  !is_minimized
    && !is_inactive_tab
    && (shows_real_window || has_part_on_screen)
}

/// Whether part of `window`'s tile lies in its monitor's working area,
/// which a resting peek is cut at.
fn is_on_screen(window: &WindowContainer) -> bool {
  let rect = window.to_rect().and_then(|rect| {
    window
      .total_border_delta()
      .map(|delta| rect.apply_delta(&delta, None))
  });

  match (rect, window.monitor()) {
    (Ok(rect), Some(monitor)) => {
      rect.intersection_area(&monitor.native_properties().working_area) > 0
    }
    _ => false,
  }
}

#[cfg(test)]
mod tests {
  use wm_common::ParsedConfig;

  use super::{slides_with_switch, workspace_switch_direction};
  use crate::{
    test_utils::mock_workspace_configs, user_config::UserConfig,
  };

  #[test]
  fn dynamic_and_special_workspaces_slide_from_where_they_sit() {
    let mut value = ParsedConfig::default();
    value.general.dynamic_workspaces = true;
    value.workspaces = mock_workspace_configs(&["1", "2", "3"]);
    let config = UserConfig::from_parsed(value);
    let special = config.value.special_workspace.name.clone();

    assert_eq!(workspace_switch_direction("2", "1", &config), 1);
    assert_eq!(workspace_switch_direction("1", "3", &config), -1);

    // A dynamic workspace comes after the configured ones.
    assert_eq!(workspace_switch_direction("10", "3", &config), 1);
    assert_eq!(workspace_switch_direction("2", "10", &config), -1);

    // The special workspace comes last.
    assert_eq!(workspace_switch_direction(&special, "10", &config), 1);
    assert_eq!(workspace_switch_direction("1", &special, &config), -1);
  }

  #[test]
  fn only_shown_windows_slide_unless_peeks_do() {
    // Shown by its real window.
    assert!(slides_with_switch(false, false, true, false));
    assert!(!slides_with_switch(true, false, true, false));
    assert!(!slides_with_switch(false, true, true, false));

    // Drawn by a resting peek: with some of it on screen.
    assert!(slides_with_switch(false, false, false, true));
    assert!(!slides_with_switch(false, false, false, false));
    assert!(!slides_with_switch(false, true, false, true));
    assert!(!slides_with_switch(true, false, false, true));
  }
}
