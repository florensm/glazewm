use anyhow::Context;
use uuid::Uuid;

use super::set_focused_descendant;
use crate::{
  commands::workspace::focus_workspace, models::WorkspaceTarget,
  traits::CommonGetters, user_config::UserConfig, wm_state::WmState,
};

/// Focuses the container with the given id, switching to its workspace
/// first if that is hidden.
pub fn focus_container_by_id(
  container_id: &Uuid,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let focus_target = state
    .container_by_id(*container_id)
    .context("No container with given id")?;

  if let Some(workspace) = focus_target
    .workspace()
    .filter(|workspace| !workspace.is_displayed())
  {
    focus_workspace(
      WorkspaceTarget::Name(workspace.config().name),
      state,
      config,
    )?;
  }

  // Set focus to the target container.
  set_focused_descendant(&focus_target, None);
  state.pending_sync.queue_focus_change().queue_cursor_jump();

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::focus_container_by_id;
  use crate::{
    commands::container::set_focused_descendant,
    models::{TilingWindow, Workspace},
    test_utils::{mock_config, mock_state},
    traits::CommonGetters,
  };

  #[test]
  fn focusing_a_window_on_a_hidden_workspace_shows_it() {
    let windows =
      [TilingWindow::mock().call(), TilingWindow::mock().call()];
    let [shown, hidden] = &windows;
    let workspaces =
      [("1", shown), ("2", hidden)].map(|(name, window)| {
        Workspace::mock()
          .name(name.to_string())
          .tiling_containers(vec![window.clone().into()])
          .call()
      });
    let mut state = mock_state(workspaces.to_vec());
    set_focused_descendant(&shown.clone().into(), None);
    assert!(workspaces[0].is_displayed());

    focus_container_by_id(&hidden.id(), &mut state, &mock_config())
      .unwrap();

    assert!(workspaces[1].is_displayed());
    assert!(hidden.has_focus(None));
    let redrawn = state.pending_sync.window_ids_to_redraw();
    assert!(windows.iter().all(|window| redrawn.contains(&window.id())));
  }
}
