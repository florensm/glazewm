use anyhow::Context;
use tracing::info;
use wm_common::WindowState;

use crate::{
  commands::{
    container::{move_container_within_tree, set_focused_descendant},
    workspace::activate_workspace,
  },
  models::{
    other_stack_tabs, slot_beside, WindowContainer, WorkspaceTarget,
  },
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub fn move_window_to_workspace(
  window: WindowContainer,
  target: WorkspaceTarget,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let current_workspace = window.workspace().context("No workspace.")?;
  let current_monitor =
    current_workspace.monitor().context("No monitor.")?;

  let (target_workspace_name, target_workspace) =
    state.workspace_by_target(&current_workspace, target, config)?;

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
    if target_workspace.id() == current_workspace.id() {
      return Ok(());
    }

    info!(
      "Moving window to workspace: '{}'.",
      target_workspace.config().name
    );

    let target_monitor =
      target_workspace.monitor().context("No monitor.")?;

    // Since target workspace could be on a different monitor, adjustments
    // might need to be made because of DPI.
    if current_monitor
      .has_dpi_difference(&target_monitor.clone().into())?
    {
      window.set_has_pending_dpi_adjustment(true);
    }

    // Update floating placement if the window has to cross monitors. Set
    // for this window alone, since it leaves any stack it is in.
    if target_monitor.id() != current_monitor.id() {
      window.set_own_floating_placement(
        window
          .floating_placement()
          .translate_to_center(&target_workspace.to_rect()?),
      );
    }

    if let WindowContainer::NonTilingWindow(window) = &window {
      window.set_insertion_target(None);
    }

    // Focus target is `None` if the window is not focused.
    let focus_target = state.focus_target_after_removal(&window);

    let old_tabs = other_stack_tabs(&window);

    let focus_reset_target = if target_workspace.is_displayed() {
      None
    } else {
      target_monitor.descendant_focus_order().next()
    };

    // A tiling window goes beside the target's last focused tiling window
    // (never into its stack); anything else goes at the end.
    let (target_parent, target_index) = target_workspace
      .descendant_focus_order()
      .filter_map(|descendant| descendant.as_window_container().ok())
      .find(|descendant| descendant.state() == WindowState::Tiling)
      .filter(|_| window.is_tiling_window())
      .and_then(|sibling| slot_beside(&sibling.into()))
      .unwrap_or_else(|| {
        (
          target_workspace.clone().into(),
          target_workspace.child_count(),
        )
      });

    move_container_within_tree(
      &window.clone().into(),
      &target_parent,
      target_index,
      state,
    )?;

    // When moving a focused window within the tree to another workspace,
    // the target workspace will get displayed. If moving the window e.g.
    // from monitor 1 -> 2, and the target workspace is hidden on that
    // monitor, we want to reset focus to the workspace that was displayed
    // on that monitor.
    if let Some(focus_reset_target) = focus_reset_target {
      set_focused_descendant(
        &focus_reset_target,
        Some(&target_monitor.into()),
      );
    }

    // Retain focus within the workspace from where the window was moved.
    if let Some(focus_target) = focus_target {
      set_focused_descendant(&focus_target, None);
      state.pending_sync.queue_focus_change();
    }

    match window {
      WindowContainer::NonTilingWindow(_) => {
        state.pending_sync.queue_container_to_redraw(window);
      }
      WindowContainer::TilingWindow(_) => {
        state
          .pending_sync
          .queue_containers_to_redraw(current_workspace.tiling_children())
          .queue_containers_to_redraw(target_workspace.tiling_children());
      }
    }

    state
      .pending_sync
      .queue_containers_to_redraw(old_tabs)
      .queue_workspace_to_reorder(target_workspace);
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::move_window_to_workspace;
  use crate::{
    commands::container::set_focused_descendant,
    models::{
      Container, Monitor, StackContainer, TilingContainer, TilingWindow,
      Workspace, WorkspaceTarget,
    },
    test_utils::{mock_config_with, mock_right_monitor},
    traits::CommonGetters,
    wm_state::WmState,
  };

  /// Moves a window from workspace "1" to "2", which holds `target_tiles`
  /// with `target_focus` focused last. Returns the moved window and "2".
  fn move_onto(
    target_tiles: Vec<TilingContainer>,
    target_focus: &Container,
  ) -> (TilingWindow, Workspace) {
    let moved = TilingWindow::mock().call();
    let source = Workspace::mock()
      .name("1".to_string())
      .tiling_containers(vec![moved.clone().into()])
      .call();
    let target = Workspace::mock()
      .name("2".to_string())
      .tiling_containers(target_tiles)
      .call();

    let mut state = WmState::mock(vec![
      Monitor::mock().workspaces(vec![source]).call(),
      mock_right_monitor(vec![target.clone()]),
    ]);
    set_focused_descendant(target_focus, None);
    set_focused_descendant(&moved.clone().into(), None);

    move_window_to_workspace(
      moved.clone().into(),
      WorkspaceTarget::Name("2".to_string()),
      &mut state,
      &mock_config_with(|_| {}),
    )
    .unwrap();

    // Dropping it would restore its mock windows via Win32 calls.
    std::mem::forget(state);
    (moved, target)
  }

  #[test]
  fn a_moved_window_tiles_after_the_last_focused_window() {
    let left = TilingWindow::mock().call();
    let right = TilingWindow::mock().call();

    let (moved, target) = move_onto(
      vec![left.clone().into(), right.into()],
      &left.clone().into(),
    );

    assert_eq!(
      moved.parent().map(|parent| parent.id()),
      Some(target.id())
    );
    assert_eq!(moved.index(), left.index() + 1);
  }

  #[test]
  fn a_window_moved_onto_a_stack_tiles_beside_it() {
    let first_tab = TilingWindow::mock().call();
    let last_tab = TilingWindow::mock().call();
    let stack = StackContainer::mock()
      .tiling_containers(vec![
        first_tab.clone().into(),
        last_tab.clone().into(),
      ])
      .call();

    let (moved, target) =
      move_onto(vec![stack.clone().into()], &last_tab.clone().into());

    assert_eq!(
      moved.parent().map(|parent| parent.id()),
      Some(target.id())
    );
    assert_eq!(moved.index(), stack.index() + 1);
    assert_eq!(
      stack
        .windows()
        .iter()
        .map(CommonGetters::id)
        .collect::<Vec<_>>(),
      vec![first_tab.id(), last_tab.id()]
    );
  }
}
