use anyhow::Context;
use tracing::{info, warn};
use wm_common::WindowState;

use crate::{
  commands::{
    container::{
      emit_focused_container_moved, move_container_within_tree,
      relocate_container, replace_container, resize_tiling_container,
    },
    window::update_stack_state,
  },
  models::{
    slot_beside, Container, InsertionTarget, StackContainer,
    WindowContainer,
  },
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Updates the state of a window.
///
/// Adds the window for redraw if there is a state change.
///
/// Returns the window after the state change.
pub fn update_window_state(
  window: WindowContainer,
  target_state: WindowState,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  // A window whose stack changed state since the caller got it (e.g. one
  // of several windows updated in a loop) was replaced by a container of
  // the same ID.
  let window = if window.is_detached() {
    state
      .window_by_id(window.id())
      .context("Window is no longer managed.")?
  } else {
    window
  };

  if window.state() == target_state {
    return Ok(window);
  }

  // Mark for state-change animation so `platform_sync` allows a
  // `window_move` animation across the tiling/floating boundary for this
  // window.
  state.pending_sync.mark_window_state_change(window.id());

  info!("Updating window state: {:?}.", target_state);

  // Capture the minimize surrogate while the window is still restored and
  // on screen. `set_non_tiling` below calls the platform `minimize()`,
  // after which the window has no DWM thumbnail left to clone.
  if target_state == WindowState::Minimized
    && !window.native_properties().is_minimized
  {
    super::animate_away(
      &window,
      crate::animation::AwayTransition::Minimize,
      state,
      config,
    );
  }

  // Coming back from minimized: let `platform_sync` play the
  // `window_minimize` transition inwards. Marked here rather than in
  // `handle_window_minimize_ended` so it covers both ways a window comes
  // back -- that handler only runs for an OS-driven restore (taskbar
  // click), while `toggle-minimized` changes the state straight through
  // this function and never produces a minimize-ended event.
  if window.state() == WindowState::Minimized
    && target_state != WindowState::Minimized
  {
    state.pending_sync.mark_window_restore(window.id());
  }

  // A stack changes state as a whole, like a single window.
  if let Some(stack) = window
    .parent()
    .and_then(|parent| parent.as_stack().cloned())
  {
    return set_stack_state(window, &stack, target_state, state, config);
  }

  match target_state {
    WindowState::Tiling => set_tiling(&window, state, config),
    _ => set_non_tiling(window, &target_state, state),
  }
}

/// Updates the state of `window`'s whole stack.
#[allow(clippy::needless_pass_by_value)]
fn set_stack_state(
  window: WindowContainer,
  stack: &StackContainer,
  target_state: WindowState,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  // As for a single window, the minimized state follows the native one.
  if target_state == WindowState::Minimized
    && !window.native_properties().is_minimized
  {
    if let Err(err) = window.native().minimize() {
      warn!("Failed to minimize window: {}", err);
    }

    return Ok(window);
  }

  update_stack_state(stack, target_state, state, config)?;

  stack
    .windows()
    .into_iter()
    .find(|tab| tab.id() == window.id())
    .context("Window is no longer in its stack.")
}

/// Updates the state of a window to be `WindowState::Tiling`.
fn set_tiling(
  window: &WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  let window = window
    .as_non_tiling_window()
    .context("Invalid window state.")?
    .clone();

  let workspace =
    window.workspace().context("Window has no workspace.")?;

  // Check whether insertion target is still valid. A stack that is no
  // longer tiling can't take a tiling window.
  let insertion_target =
    window.insertion_target().filter(|insertion_target| {
      insertion_target
        .target_parent
        .workspace()
        .is_some_and(|target| target.id() == workspace.id())
        && insertion_target
          .target_parent
          .as_stack()
          .is_none_or(StackContainer::is_tiling)
    });

  // Get the position in the tree to insert the new tiling window. This
  // will be the window's previous tiling position if it has one, or
  // instead beside the last focused tiling window in the workspace (or
  // beside its stack).
  let (target_parent, target_index) = insertion_target
    .as_ref()
    .map(|insertion_target| {
      (
        insertion_target.target_parent.clone(),
        insertion_target.target_index,
      )
    })
    .or_else(|| {
      workspace
        .descendant_focus_order()
        .find(Container::is_tiling_window)
        .and_then(|focused| slot_beside(&focused))
    })
    // Default to inserting at the end of the workspace.
    .unwrap_or((workspace.clone().into(), workspace.child_count()));

  let tiling_window = window.to_tiling(config.value.gaps.clone());

  // Replace the original window with the created tiling window.
  replace_container(
    &tiling_window.clone().into(),
    &window.parent().context("No parent.")?,
    window.index(),
  )?;

  // No split is flattened, as its size goes by the siblings it has in
  // `target_parent`.
  let tiling_container: Container = tiling_window.clone().into();
  relocate_container(&tiling_container, &target_parent, target_index)?;

  if let Some(insertion_target) = &insertion_target {
    let tiling_window = tiling_window.clone().into();
    let target_size = insertion_target.restored_size(&tiling_window);
    resize_tiling_container(&tiling_window, target_size);
  }

  emit_focused_container_moved(&tiling_container, state)?;

  // Not only `target_parent`'s children: the workspace's outer gaps go by
  // how many tiles it has.
  state
    .pending_sync
    .queue_containers_to_redraw(workspace.tiling_children())
    .queue_workspace_to_reorder(workspace);

  Ok(tiling_window.into())
}

/// Updates the state of a window to be either `WindowState::Floating`,
/// `WindowState::Fullscreen`, or `WindowState::Minimized`.
fn set_non_tiling(
  window: WindowContainer,
  target_state: &WindowState,
  state: &mut WmState,
) -> anyhow::Result<WindowContainer> {
  // A window can only be updated to a minimized state if it is
  // natively minimized.
  // TODO: Consider doing the same for maximized and fullscreen states.
  if *target_state == WindowState::Minimized
    && !window.native_properties().is_minimized
  {
    info!("No window state update. Minimizing window.");

    // TODO: Instead of doing the platform call directly here, instead add
    // a `queue_state_change` method to `PendingSync`.
    if let Err(err) = window.native().minimize() {
      warn!("Failed to minimize window: {}", err);
    }

    return Ok(window);
  }

  let workspace = window.workspace().context("No workspace.")?;

  match window {
    WindowContainer::NonTilingWindow(window) => {
      let current_state = window.state();

      // Update the window's previous state if the discriminant changes.
      // TODO: Move out handling of active drag. Can then simplify calls to
      // `set_active_drag` in `handle_window_moved_or_resized_end`.
      if !current_state.is_same_state(target_state)
        && window.active_drag().is_none()
      {
        window.set_prev_state(current_state);
        state.pending_sync.queue_workspace_to_reorder(workspace);
      }

      window.set_state(target_state.clone());
      state.pending_sync.queue_container_to_redraw(window.clone());

      // Mark as fullscreen immediately to ensure browser APIs work during
      // animation.
      if matches!(target_state, WindowState::Fullscreen(_)) {
        if let Err(err) = window.native().mark_fullscreen(true) {
          warn!(
            "Failed to mark window as fullscreen immediately: {}",
            err
          );
        }
      }

      Ok(window.into())
    }
    WindowContainer::TilingWindow(window) => {
      let parent = window.parent().context("No parent")?;

      let non_tiling_window = window.to_non_tiling(
        target_state.clone(),
        InsertionTarget::of(&window.clone().into()),
      );

      // Non-tiling windows should always be direct children of the
      // workspace.
      if parent != workspace.clone().into() {
        move_container_within_tree(
          &window.clone().into(),
          &workspace.clone().into(),
          workspace.child_count(),
          state,
        )?;
      }

      replace_container(
        &non_tiling_window.clone().into(),
        &workspace.clone().into(),
        window.index(),
      )?;

      state
        .pending_sync
        .queue_container_to_redraw(non_tiling_window.clone())
        .queue_containers_to_redraw(workspace.tiling_children())
        .queue_workspace_to_reorder(workspace);

      // Mark as fullscreen immediately to ensure browser APIs work during
      // animation.
      if matches!(target_state, WindowState::Fullscreen(_)) {
        if let Err(err) = non_tiling_window.native().mark_fullscreen(true)
        {
          warn!(
            "Failed to mark window as fullscreen immediately: {}",
            err
          );
        }
      }

      Ok(non_tiling_window.into())
    }
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{FloatingStateConfig, WindowState};

  use super::update_window_state;
  use crate::{
    commands::container::{
      resize_tiling_container, set_focused_descendant,
    },
    models::{
      Monitor, NonTilingWindow, SplitContainer, StackContainer,
      TilingWindow, WindowContainer, Workspace,
    },
    test_utils::{
      assert_unmoved, mock_config, mock_gapped_column, mock_gapped_config,
      mock_gapped_window, mock_inner_gaps, mock_state, window_rects,
    },
    traits::CommonGetters,
    wm_state::WmState,
  };

  #[test]
  fn a_tiled_window_goes_beside_a_focused_stack_not_into_it() {
    let tab = TilingWindow::mock().call();
    let other_tab = TilingWindow::mock().call();
    let stack = StackContainer::mock()
      .tiling_containers(vec![tab.clone().into(), other_tab.into()])
      .call();
    let floating = NonTilingWindow::mock().call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![stack.clone().into()])
      .non_tiling_windows(vec![floating.clone()])
      .call();
    let mut state = WmState::mock(vec![Monitor::mock()
      .workspaces(vec![workspace.clone()])
      .call()]);
    set_focused_descendant(&tab.into(), None);

    let tiled = update_window_state(
      floating.into(),
      WindowState::Tiling,
      &mut state,
      &mock_config(),
    )
    .unwrap();

    assert_eq!(
      tiled.parent().map(|parent| parent.id()),
      Some(workspace.id())
    );
    assert_eq!(tiled.index(), stack.index() + 1);
    assert_eq!(stack.child_count(), 2);

    // Dropping it would restore its mock windows via Win32 calls.
    std::mem::forget(state);
  }

  /// Floats `window` and tiles it again, which has to put every window of
  /// `workspace` back where it was.
  fn assert_returns(window: &TilingWindow, workspace: &Workspace) {
    let mut state = mock_state(vec![workspace.clone()]);
    let config = mock_gapped_config();
    set_focused_descendant(&window.clone().into(), None);
    let before = window_rects(workspace);
    let mut window: WindowContainer = window.clone().into();

    for target in [
      WindowState::Floating(FloatingStateConfig::default()),
      WindowState::Tiling,
    ] {
      window =
        update_window_state(window, target, &mut state, &config).unwrap();
    }

    assert_unmoved(workspace, &before);
  }

  #[test]
  fn a_window_alone_in_a_split_goes_back_there() {
    let [left, middle, right] =
      std::array::from_fn(|_| mock_gapped_window());
    let split = mock_gapped_column(vec![middle.clone().into()]);
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![left.into(), split.into(), right.into()])
      .call();

    assert_returns(&middle, &workspace);
  }

  #[test]
  fn a_window_goes_back_to_its_share_of_a_split() {
    let [left, top, bottom] =
      std::array::from_fn(|_| mock_gapped_window());
    let column =
      mock_gapped_column(vec![top.clone().into(), bottom.into()]);
    resize_tiling_container(&top.clone().into(), 0.3);
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![left.into(), column.into()])
      .call();

    assert_returns(&top, &workspace);
  }

  #[test]
  fn a_stack_goes_back_above_windows_side_by_side() {
    let [left, tab, third, fourth] =
      std::array::from_fn(|_| mock_gapped_window());
    let stack = StackContainer::mock()
      .tiling_containers(vec![tab.clone().into()])
      .call();
    let row = SplitContainer::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![third.into(), fourth.into()])
      .call();
    let column = mock_gapped_column(vec![stack.into(), row.into()]);
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![left.into(), column.into()])
      .call();

    assert_returns(&tab, &workspace);
  }
}
