use anyhow::Context;
use wm_common::{WindowState, WmEvent};

use crate::{
  commands::container::{
    detach_container, flatten_redundant_splits, set_focused_descendant,
  },
  models::{other_stack_tabs, WindowContainer},
  traits::{CommonGetters, WindowGetters},
  wm_state::WmState,
};

/// Detaches a closing window from the container tree and reflows its
/// siblings without removing the active close animation.
///
/// Called at the start of a close animation so sibling windows begin their
/// reflow animations immediately, in parallel with the close surrogate.
/// The animation state is intentionally preserved here because
/// `AnimationManager::update_internal` continues driving the surrogate and
/// sends `WM_CLOSE` once the animation completes.
///
/// The window stays tracked in `WmState::closing_windows` until its app
/// acts on the close, so that it can be put back if the app keeps it open.
pub fn detach_window_for_close(
  window: &WindowContainer,
  animation_duration: std::time::Duration,
  state: &mut WmState,
) -> anyhow::Result<()> {
  state.closing_windows.track(
    window.id(),
    window.native().hwnd().0,
    animation_duration,
    std::time::Instant::now(),
  );

  detach_and_refocus(window, state)
}

#[allow(clippy::needless_pass_by_value)]
pub fn unmanage_window(
  window: WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  drop_visuals(&window, state);
  detach_and_refocus(&window, state)
}

/// Ends the animations of a `window` that leaves the tree, and drops what
/// is drawn along with it.
pub(super) fn drop_visuals(window: &WindowContainer, state: &mut WmState) {
  state.animation_manager.remove_animation(&window.id());
  // Here rather than in `platform_sync`, which an unfocused window's
  // removal may not lead to (see below).
  state.animation_manager.peeks.forget_entering(&window.id());
  state.animation_manager.drop_companion_cover(&window.id());

  // Destroy any static backdrop/border overlay owned by this window
  // directly, rather than leaving it for `sync_overlays`'s retain-based
  // cleanup on the next `platform_sync`. That cleanup only runs when
  // `pending_sync` has changes, but `focus_target_after_removal` returns
  // `None` -- queuing no change -- whenever the unmanaged window wasn't
  // focused, which is common for a floating window that was closed,
  // hidden, or found invalid in the background. Without this, the overlay
  // window it owns is never destroyed and lingers on screen as a ghost
  // until some unrelated later sync happens to run (mirrors the equivalent
  // cleanup for completed close animations in
  // `AnimationManager::update_internal`).
  state.window_overlays.remove(&window.id());

  // A window closed mid-drag never ends its drag.
  if window.active_drag().is_some() {
    crate::drop_indicator::hide_drop_indicator(state);
  }
}

/// Detaches `window` from the container tree and moves focus on from it.
fn detach_and_refocus(
  window: &WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  // Get container to switch focus to after the window has been removed.
  let focus_target = state.focus_target_after_removal(window);

  detach_window(window, state)?;
  emit_unmanaged(window, state);

  // Reassign focus to suitable target.
  if let Some(focus_target) = focus_target {
    set_focused_descendant(&focus_target, None);
    state.pending_sync.queue_focus_change();
    state.unmanaged_or_minimized_timestamp =
      Some(std::time::Instant::now());
  }

  Ok(())
}

pub(super) fn emit_unmanaged(window: &WindowContainer, state: &WmState) {
  state.emit_event(WmEvent::WindowUnmanaged {
    unmanaged_id: window.id(),
    #[allow(clippy::cast_possible_wrap, clippy::unnecessary_cast)]
    unmanaged_handle: window.native().id().0 as isize,
  });
}

/// Detaches `window` from the container tree and reflows its siblings.
pub(super) fn detach_window(
  window: &WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let ancestors = window.ancestors().collect::<Vec<_>>();

  let other_tabs = other_stack_tabs(window);
  let is_stacked = is_stacked(window);

  detach_container(window.clone().into())?;
  state.pending_sync.queue_containers_to_redraw(other_tabs);

  if is_stacked {
    state.pending_sync.queue_tab_bar_update();
  }

  state.window_target_positions.remove(&window.id());

  // After detaching the container, flatten any redundant split containers.
  // For example, in the layout V[1 H[2]] where container 1 is detached to
  // become V[H[2]], this will then need to be flattened to V[2].
  flatten_redundant_splits(&ancestors)?;

  // Sibling containers need to be redrawn if the window was tiling.
  if window.state() == WindowState::Tiling {
    let ancestor_to_redraw = ancestors
      .into_iter()
      .find(|ancestor| !ancestor.is_detached())
      .context("No ancestor to redraw.")?;

    state
      .pending_sync
      .queue_containers_to_redraw(ancestor_to_redraw.tiling_children());
  }

  Ok(())
}

/// Whether `window` is a stack's tab.
///
/// Its tab bar is then synced explicitly once it's removed: the last tab
/// of a floating stack, unless focused, leaves nothing else to sync, and
/// the bar kept showing it.
fn is_stacked(window: &WindowContainer) -> bool {
  window
    .parent()
    .is_some_and(|parent| parent.as_stack().is_some())
}

/// Unmanages `window` if another app has embedded it into one of its own
/// windows. Returns whether it did.
///
/// Tabbing apps reparent a window, then hide and re-show it within
/// milliseconds. By the time the hide event is handled the window is
/// visible again, so without this check it stays managed: tiled, bordered
/// and positioned as if it were still top-level.
pub fn unmanage_if_embedded(
  window: WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<bool> {
  if window.native().is_top_level() {
    return Ok(false);
  }

  tracing::info!("Window embedded into another window: {window}");
  unmanage_window(window, state)?;
  Ok(true)
}

#[cfg(test)]
mod tests {
  use wm_platform::Rect;

  use super::unmanage_window;
  use crate::{
    commands::container::{attach_container, set_focused_descendant},
    models::{
      Monitor, NonTilingWindow, SplitContainer, StackContainer,
      TilingWindow, Workspace,
    },
    test_utils::{
      is_near, mock_gapped_column, mock_gapped_window, mock_inner_gaps,
      mock_state,
    },
    traits::{CommonGetters, PositionGetters},
    wm_state::WmState,
  };

  #[test]
  fn unfocused_floating_stacks_last_tab_syncs_its_tab_bar() {
    let focused = TilingWindow::mock().call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![focused.clone().into()])
      .call();
    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();
    // Never dropped, which would restore its mock windows via Win32 calls.
    let mut state =
      std::mem::ManuallyDrop::new(WmState::mock(vec![monitor]));

    let tab = NonTilingWindow::mock().call();
    let stack = StackContainer::mock().name("details".to_string()).call();
    attach_container(&tab.clone().into(), &stack.clone().into(), None)
      .unwrap();
    attach_container(&stack.clone().into(), &workspace.into(), None)
      .unwrap();
    set_focused_descendant(&focused.into(), None);
    state.pending_sync.clear();

    unmanage_window(tab.into(), &mut state).unwrap();

    assert!(stack.is_detached());
    assert!(state.pending_sync.needs_tab_bar_update());
  }

  #[test]
  fn closing_a_window_only_moves_those_taking_its_place() {
    let [left, top, third, fourth] =
      std::array::from_fn(|_| mock_gapped_window());
    let row = SplitContainer::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![third.clone().into(), fourth.clone().into()])
      .call();
    let column = mock_gapped_column(vec![top.clone().into(), row.into()]);
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![left.clone().into(), column.into()])
      .call();
    let mut state = mock_state(vec![workspace.clone()]);
    let (left_rect, third_rect) =
      (left.to_rect().unwrap(), third.to_rect().unwrap());

    unmanage_window(top.into(), &mut state).unwrap();

    assert!(is_near(&left.to_rect().unwrap(), &left_rect));
    let grown =
      Rect::from_ltrb(third_rect.left, 0, third_rect.right, 1000);
    assert!(is_near(&third.to_rect().unwrap(), &grown));

    // The row still shares its half of the workspace.
    unmanage_window(third.into(), &mut state).unwrap();

    assert!(is_near(&left.to_rect().unwrap(), &left_rect));
    let grown = Rect::from_ltrb(third_rect.left, 0, 1680, 1000);
    assert!(is_near(&fourth.to_rect().unwrap(), &grown));
  }
}
