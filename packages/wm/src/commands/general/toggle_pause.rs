use wm_common::WmEvent;

use crate::{
  events::handle_window_moved_or_resized_end, user_config::UserConfig,
  wm_state::WmState,
};

/// Pauses or unpauses the WM.
pub fn toggle_pause(state: &mut WmState, config: &UserConfig) {
  let is_paused = !state.is_paused;
  state.is_paused = is_paused;

  // Drags aren't followed while paused, so one in progress ends here, and
  // clicks reach every window.
  if is_paused {
    for window in state.windows() {
      if let Err(err) =
        handle_window_moved_or_resized_end(&window, None, state, config)
      {
        tracing::warn!("Failed to end the drag of {window}: {err:?}");
      }
    }
    state.click_guard.guard([]);
    state.animation_manager.peeks.drop_unused_surfaces();
  }

  // Redraw full container tree on unpause.
  if !is_paused {
    state
      .pending_sync
      .queue_container_to_redraw(state.root_container.clone());
  }

  state.emit_event(WmEvent::PauseChanged { is_paused });
}

#[cfg(test)]
mod tests {
  use wm_common::{ActiveDrag, ActiveDragOperation};

  use super::toggle_pause;
  use crate::{
    events::float_for_drag,
    models::{TilingWindow, Workspace},
    test_utils::{mock_config, mock_state},
    traits::{CommonGetters, PositionGetters, WindowGetters},
  };

  #[test]
  fn pausing_drops_a_dragged_window() {
    let (dragged, other) =
      (TilingWindow::mock().call(), TilingWindow::mock().call());
    let workspace = Workspace::mock()
      .tiling_containers(vec![dragged.clone().into(), other.into()])
      .call();
    let mut state = mock_state(vec![workspace.clone()]);
    let config = mock_config();

    dragged.set_active_drag(Some(ActiveDrag {
      operation: Some(ActiveDragOperation::Move),
      is_from_floating: false,
      initial_position: dragged.to_rect().unwrap(),
    }));
    float_for_drag(&dragged.into(), false, &mut state, &config).unwrap();
    assert_eq!(workspace.tiling_children().count(), 1);

    toggle_pause(&mut state, &config);

    assert!(state.is_paused);
    assert_eq!(workspace.tiling_children().count(), 2);
    assert!(state.windows().iter().all(|w| w.active_drag().is_none()));
  }
}
