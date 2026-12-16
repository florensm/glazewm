use tracing::info;
use wm_common::WindowRuleEvent;
use wm_platform::NativeWindow;

use crate::{
  commands::window::run_window_rules,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub fn handle_window_title_changed(
  native_window: &NativeWindow,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let Some(window) = state.window_from_native(native_window) else {
    return Ok(());
  };

  info!("Window title changed: {window}");

  let title = window.native().title();

  window.update_native_properties(|properties| {
    properties.title = title;
  });

  // Tab bars are synced on redraw, so redraw a stacked window to update
  // its tab's title.
  if window
    .parent()
    .is_some_and(|parent| parent.as_stack().is_some())
  {
    state.pending_sync.queue_container_to_redraw(window.clone());
  }

  run_window_rules(window, &WindowRuleEvent::TitleChange, state, config)?;

  Ok(())
}
