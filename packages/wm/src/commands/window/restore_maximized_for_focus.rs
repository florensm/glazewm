use wm_common::{FullscreenStateConfig, WindowState};

use crate::{
  commands::{
    container::set_focused_descendant, window::update_window_state,
  },
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Restores windows maximized on the focused tile's workspace.
///
/// Focusing a tile brings every tile of its workspace to the front (see
/// `windows_to_bring_to_front`), which leaves a maximized window there
/// below all of them rather than only below the focused one. Only for a
/// focus change, so a window maximizing itself in the background stays
/// maximized; true fullscreen windows (e.g. games) are left alone.
pub fn restore_maximized_for_focus(
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  if !state.pending_sync.needs_focus_update()
    && !state.pending_sync.needs_focused_effect_update()
  {
    return Ok(());
  }

  let Some(focused) = state
    .focused_container()
    .and_then(|container| container.as_window_container().ok())
    .filter(|window| window.state() == WindowState::Tiling)
  else {
    return Ok(());
  };
  let Some(workspace) = focused.workspace() else {
    return Ok(());
  };

  let maximized = workspace
    .descendants()
    .filter_map(|container| container.as_window_container().ok())
    .filter(|window| {
      matches!(
        window.state(),
        WindowState::Fullscreen(FullscreenStateConfig {
          maximized: true,
          ..
        })
      )
    })
    .collect::<Vec<_>>();

  if maximized.is_empty() {
    return Ok(());
  }

  for window in maximized {
    tracing::info!(
      "Restoring maximized window for the focused tile: {window}"
    );
    let target_state = window.toggled_state(window.state(), config);
    update_window_state(window, target_state, state, config)?;
  }

  // Taking a restored window back into the tree can move focus to it.
  if let Some(focused) = state.window_by_id(focused.id()) {
    set_focused_descendant(&focused.into(), None);
  }

  Ok(())
}
