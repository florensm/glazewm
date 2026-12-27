use anyhow::Context;
use wm_platform::MonitorSelector;

use crate::{
  commands::workspace::focus_workspace, models::WorkspaceTarget,
  user_config::UserConfig, wm_state::WmState,
};

/// Focuses the monitor `selector` refers to.
pub fn focus_monitor(
  selector: &MonitorSelector,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  let target_monitor = state
    .monitor_by_selector(selector)
    .with_context(|| format!("Monitor '{selector}' was not found."))?;

  let workspace_name = target_monitor
    .displayed_workspace()
    .map(|workspace| workspace.config().name)
    .context("Failed to get target workspace name.")?;

  focus_workspace(WorkspaceTarget::Name(workspace_name), state, config)
}
