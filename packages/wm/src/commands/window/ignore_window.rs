use super::unmanage_window::{
  detach_window, drop_visuals, emit_unmanaged,
};
use crate::{
  models::WindowContainer,
  traits::{CommonGetters, WindowGetters},
  wm_state::WmState,
};

/// Stops managing `window` for as long as it exists, leaving it focused if
/// it is.
#[allow(clippy::needless_pass_by_value)]
pub fn ignore_window(
  window: WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let native = window.native().clone();

  // One ignored by a rule as it opens was never seen to be managed, and is
  // still as its app left it but for a cloak `manage_window` undoes.
  let was_placed =
    state.window_target_positions.contains_key(&window.id());

  state.ignored_windows.push(native.clone());
  drop_visuals(&window, state);
  detach_window(&window, state)?;

  if was_placed {
    emit_unmanaged(&window, state);

    // Refused for e.g. an app run as administrator when the WM isn't. The
    // window is ignored all the same.
    if let Err(err) = native.release() {
      tracing::warn!("Failed to show ignored window: {err}");
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_platform::Rect;

  use super::ignore_window;
  use crate::{
    models::{StackContainer, TilingWindow, Workspace},
    test_utils::{child_ids, mock_state},
    traits::{CommonGetters, WindowGetters},
  };

  #[test]
  fn ignoring_the_shown_tab_shows_another() {
    let tabs =
      std::array::from_fn::<_, 3, _>(|_| TilingWindow::mock().call());
    let stack = StackContainer::mock()
      .tiling_containers(tabs.iter().cloned().map(Into::into).collect())
      .call();
    let mut state = mock_state(vec![Workspace::mock()
      .tiling_containers(vec![stack.clone().into()])
      .call()]);
    let [shown, next, last] = tabs;

    ignore_window(shown.clone().into(), &mut state).unwrap();

    assert!(shown.is_detached());
    assert!(state.ignored_windows.contains(&shown.native()));
    assert_eq!(child_ids(&stack), vec![next.id(), last.id()]);
    assert!(state
      .pending_sync
      .window_ids_to_redraw()
      .contains(&next.id()));
    assert!(state.pending_sync.needs_tab_bar_update());
  }

  #[test]
  fn a_window_that_cant_be_shown_is_still_ignored() {
    let window = TilingWindow::mock().call();
    let mut state = mock_state(vec![Workspace::mock()
      .tiling_containers(vec![window.clone().into()])
      .call()]);
    state
      .window_target_positions
      .insert(window.id(), Rect::from_xy(0, 0, 800, 600));

    ignore_window(window.clone().into(), &mut state).unwrap();

    assert!(window.is_detached());
    assert!(state.ignored_windows.contains(&window.native()));
  }
}
