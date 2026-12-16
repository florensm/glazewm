use super::{join_stack, new_stack, wrap_window_in_stack};
use crate::{
  models::{StackContainer, WindowContainer},
  traits::CommonGetters,
  user_config::UserConfig,
  wm_state::WmState,
};

/// Finds the stack named `name` on any workspace.
pub fn find_named_stack(
  state: &WmState,
  name: &str,
) -> Option<StackContainer> {
  state
    .root_container
    .descendants()
    .filter_map(|container| container.as_stack().cloned())
    .find(|stack| stack.name().as_deref() == Some(name))
}

/// Creates an empty stack named `name`, ready to receive windows.
pub fn new_named_stack(name: &str, config: &UserConfig) -> StackContainer {
  let stack = new_stack(config);

  stack.set_name(name.to_string());
  stack
}

/// Moves `window` into the stack named `name`, which may be on any
/// workspace, giving it the stack's state.
///
/// When no such stack exists, one is created in place of the window.
/// Returns the window, which is a new container if its state changed
/// between tiling and non-tiling.
pub fn move_to_stack(
  window: WindowContainer,
  name: &str,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  if let Some(stack) = find_named_stack(state, name) {
    let index = stack.new_tab_index(config.value.stack.new_tab_position);
    return join_stack(window, &stack, index, state, config);
  }

  let stack = new_named_stack(name, config);
  wrap_window_in_stack(&window, &stack, state)?;
  Ok(window)
}
