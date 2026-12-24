use anyhow::Context;
use wm_common::WindowState;

use super::{float_out_of_stack, new_stack, wrap_window_in_stack};
use crate::{
  commands::container::flatten_stack_container,
  layout::scrolling::column_workspace,
  models::{StackContainer, TilingWindow, WindowContainer},
  traits::{CommonGetters, TilingSizeGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Toggles `window` into or out of a `StackContainer`.
///
/// A window taken out of a tiling stack is tiled right after it, and one
/// taken out of a floating stack floats on its own. A window not in a
/// stack is wrapped in a new stack in its place, keeping its state.
pub fn toggle_stack(
  window: &WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let parent = window.parent().context("Window has no parent.")?;

  match (window, parent.as_stack()) {
    (WindowContainer::TilingWindow(window), Some(stack)) => {
      remove_from_tiling_stack(window, stack, state)
    }
    (WindowContainer::NonTilingWindow(_), Some(_)) => {
      float_out_of_stack(window, state, config)
    }
    (_, None) if window.state() == WindowState::Minimized => Ok(()),
    (_, None) => wrap_window_in_stack(window, &new_stack(config), state),
  }
}

/// Moves `window` out of its tiling `stack`, tiled right after it.
///
/// It takes its share of the stack's slot, one per tab, or in a scrolling
/// layout a column as wide as the stack's.
pub(crate) fn remove_from_tiling_stack(
  window: &TilingWindow,
  stack: &StackContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let stack_parent =
    stack.parent().context("Stack container has no parent.")?;

  let stack_index = stack.index();
  let stack_focus_index = stack.focus_index();
  let stack_tiling_size = stack.tiling_size();

  #[allow(clippy::cast_precision_loss)]
  let tab_share = stack_tiling_size / stack.child_count() as f32;
  let (window_tiling_size, remaining_tiling_size) =
    if column_workspace(stack).is_some() {
      (stack_tiling_size, stack_tiling_size)
    } else {
      (tab_share, stack_tiling_size - tab_share)
    };

  // A window taken out of a stack is never auto-stacked again.
  state.auto_stack.mark_settled(window.native().id());

  // Remove the window from the stack.
  stack
    .borrow_children_mut()
    .retain(|c| c.id() != window.id());

  stack
    .borrow_child_focus_order_mut()
    .retain(|id| *id != window.id());

  *window.borrow_parent_mut() = None;

  // Normalize remaining children so their internal tiling sizes sum to
  // 1.0 after the window is removed.
  let remaining_tabs = stack.tiling_children().collect::<Vec<_>>();
  let remaining_size: f32 = remaining_tabs
    .iter()
    .map(TilingSizeGetters::tiling_size)
    .sum();
  if remaining_size > 0.0 {
    for child in &remaining_tabs {
      child.set_tiling_size(child.tiling_size() / remaining_size);
    }
  }

  stack.set_tiling_size(remaining_tiling_size);

  // Re-insert the window into the stack's parent, right after the stack.
  stack_parent
    .borrow_children_mut()
    .insert(stack_index + 1, window.clone().into());

  stack_parent
    .borrow_child_focus_order_mut()
    .insert(stack_focus_index, window.id());

  *window.borrow_parent_mut() = Some(stack_parent.clone());
  window.set_tiling_size(window_tiling_size);

  if stack.is_redundant_with(stack.child_count()) {
    flatten_stack_container(stack.clone())?;
  }

  // The window, the former tabs, one of which may be shown now, and their
  // neighbours, which the gap between the two takes room from.
  state
    .pending_sync
    .queue_containers_to_redraw(stack_parent.tiling_children());

  Ok(())
}

#[cfg(test)]
mod tests {
  use std::mem::ManuallyDrop;

  use wm_common::Layout;

  use super::toggle_stack;
  use crate::{
    models::{Monitor, StackContainer, TilingWindow, Workspace},
    test_utils::{child_ids, mock_config},
    traits::{CommonGetters, TilingSizeGetters},
    wm_state::WmState,
  };

  struct Setup {
    /// Never dropped, which would restore its mock windows via Win32
    /// calls.
    state: ManuallyDrop<WmState>,
    workspace: Workspace,
    alone: TilingWindow,
    stack: StackContainer,
    tabs: Vec<TilingWindow>,
  }

  /// A window beside a stack of `tab_count` tabs, half the workspace
  /// each. The tabs are all of size 1, as in a stack that was dragged.
  fn setup(tab_count: usize, name: Option<&str>, layout: Layout) -> Setup {
    let alone = TilingWindow::mock().call();
    let tabs = (0..tab_count)
      .map(|_| TilingWindow::mock().call())
      .collect::<Vec<_>>();
    let stack = StackContainer::mock()
      .maybe_name(name.map(ToString::to_string))
      .tiling_containers(tabs.iter().cloned().map(Into::into).collect())
      .call();
    for tab in &tabs {
      tab.set_tiling_size(1.);
    }

    let workspace = Workspace::mock()
      .tiling_containers(vec![alone.clone().into(), stack.clone().into()])
      .call();
    workspace.set_layout(layout);
    let state = WmState::mock(vec![Monitor::mock()
      .workspaces(vec![workspace.clone()])
      .call()]);

    Setup {
      state: ManuallyDrop::new(state),
      workspace,
      alone,
      stack,
      tabs,
    }
  }

  fn take_out(tab: &TilingWindow, state: &mut WmState) {
    toggle_stack(&tab.clone().into(), state, &mock_config()).unwrap();
  }

  fn assert_sizes(workspace: &Workspace, expected: &[f32]) {
    let sizes = workspace
      .tiling_children()
      .map(|child| child.tiling_size())
      .collect::<Vec<_>>();
    assert!(
      sizes.len() == expected.len()
        && sizes
          .iter()
          .zip(expected)
          .all(|(size, expected)| (size - expected).abs() < 1e-4),
      "{sizes:?} != {expected:?}"
    );
  }

  #[test]
  fn a_tab_taken_out_gets_one_tabs_share_of_the_slot() {
    let mut s = setup(3, None, Layout::Split);
    take_out(&s.tabs[0], &mut s.state);

    assert_eq!(
      child_ids(&s.workspace),
      vec![s.alone.id(), s.stack.id(), s.tabs[0].id()]
    );
    assert_sizes(&s.workspace, &[0.5, 1. / 3., 1. / 6.]);

    // The last window left takes over the stack's part of the slot.
    take_out(&s.tabs[1], &mut s.state);
    assert_eq!(
      child_ids(&s.workspace),
      vec![s.alone.id(), s.tabs[2].id(), s.tabs[1].id(), s.tabs[0].id()]
    );
    assert_sizes(&s.workspace, &[0.5, 1. / 6., 1. / 6., 1. / 6.]);
  }

  #[test]
  fn the_only_tab_of_a_named_stack_takes_its_whole_slot() {
    let mut s = setup(1, Some("web"), Layout::Split);
    s.tabs[0].set_tiling_size(0.5);
    take_out(&s.tabs[0], &mut s.state);

    assert!(s.stack.is_detached());
    assert_sizes(&s.workspace, &[0.5, 0.5]);
  }

  #[test]
  fn columns_taken_out_of_a_stack_are_as_wide_as_it() {
    let mut s = setup(3, None, Layout::Scrolling);
    take_out(&s.tabs[0], &mut s.state);
    assert_sizes(&s.workspace, &[0.5, 0.5, 0.5]);

    take_out(&s.tabs[1], &mut s.state);
    assert_sizes(&s.workspace, &[0.5, 0.5, 0.5, 0.5]);
  }

  #[test]
  fn the_neighbours_make_room_for_the_new_gap() {
    let mut s = setup(2, None, Layout::Split);
    take_out(&s.tabs[0], &mut s.state);

    let redrawn = s.state.windows_to_redraw();
    for window in std::iter::once(&s.alone).chain(&s.tabs) {
      assert!(redrawn.iter().any(|other| other.id() == window.id()));
    }
  }
}
