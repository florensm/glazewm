use anyhow::Context;
use wm_common::WmEvent;

use super::{activate_workspace, sort_workspaces};
use crate::{
  commands::container::{
    move_container_within_tree, set_focused_descendant,
  },
  models::{Monitor, Workspace},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Moves `workspace` onto `target_monitor`, activating another workspace
/// on its origin monitor if it was the only one there, not counting the
/// special workspace.
pub fn move_workspace_to_monitor(
  workspace: &Workspace,
  target_monitor: &Monitor,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let origin_monitor = workspace.monitor().context("No monitor.")?;
  let was_displayed = workspace.is_displayed();

  // Read before the move, after which a focused workspace is displayed
  // on the target monitor instead. A new monitor has none yet.
  let displayed_workspace = target_monitor.displayed_workspace();

  move_container_within_tree(
    &workspace.clone().into(),
    &target_monitor.clone().into(),
    target_monitor.child_count(),
    state,
  )?;

  let windows = workspace
    .descendants()
    .filter_map(|descendant| descendant.as_window_container().ok());

  for window in windows {
    window.set_has_pending_dpi_adjustment(true);

    window.set_floating_placement(
      window
        .floating_placement()
        .translate_to_center(&workspace.to_rect()?),
    );
  }

  state
    .pending_sync
    .queue_container_to_redraw(workspace.clone());

  if let Some(displayed_workspace) = displayed_workspace {
    state
      .pending_sync
      .queue_container_to_redraw(displayed_workspace);
  }

  let other_workspace = || {
    let workspaces = origin_monitor.workspaces();
    workspaces.into_iter().find(|other| !other.is_special())
  };
  if other_workspace().is_none() {
    activate_workspace(None, Some(origin_monitor.clone()), state, config)?;

    // In front of the special workspace, which only shows when summoned.
    if let Some(activated) = other_workspace().filter(|_| was_displayed) {
      set_focused_descendant(
        &activated.into(),
        Some(&origin_monitor.clone().into()),
      );
    }
  }

  // Redraw the workspace on the origin monitor.
  state.pending_sync.queue_container_to_redraw(
    origin_monitor
      .displayed_workspace()
      .context("No displayed workspace.")?,
  );

  sort_workspaces(target_monitor, config)?;

  state.emit_event(WmEvent::WorkspaceUpdated {
    updated_workspace: workspace.to_dto()?,
  });

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::move_workspace_to_monitor;
  use crate::{
    commands::container::set_focused_descendant,
    models::{Monitor, Workspace},
    test_utils::{
      mock_config_with, mock_right_monitor, mock_workspace_configs,
    },
    wm_state::WmState,
  };

  fn workspace(name: &str) -> Workspace {
    Workspace::mock().name(name.to_string()).call()
  }

  #[test]
  fn the_special_workspace_stays_hidden_on_the_monitor_left() {
    let special = Workspace::mock()
      .name("special".to_string())
      .is_special(true)
      .call();
    let moved = workspace("1");
    let left = Monitor::mock()
      .workspaces(vec![moved.clone(), special.clone()])
      .call();
    let right = mock_right_monitor(vec![workspace("2")]);
    let mut state = WmState::mock(vec![left.clone(), right.clone()]);
    set_focused_descendant(&moved.clone().into(), None);

    let config = mock_config_with(|_| {});
    move_workspace_to_monitor(&moved, &right, &mut state, &config)
      .unwrap();

    assert!(!special.is_displayed());
    assert_eq!(left.displayed_workspace().unwrap().config().name, "3");
    assert_eq!(state.focused_container(), Some(moved.into()));
  }

  #[test]
  fn a_monitor_is_given_a_workspace_though_none_is_declared() {
    let moved = workspace("1");
    let left = Monitor::mock().workspaces(vec![moved.clone()]).call();
    let right = mock_right_monitor(vec![workspace("2")]);
    let mut state = WmState::mock(vec![left.clone(), right.clone()]);

    let config = mock_config_with(|value| {
      value.workspaces = mock_workspace_configs(&["1", "2"]);
      value.general.dynamic_workspaces = false;
    });
    move_workspace_to_monitor(&moved, &right, &mut state, &config)
      .unwrap();

    assert_eq!(left.displayed_workspace().unwrap().config().name, "3");
  }
}
