use anyhow::Context;
use wm_common::WindowState;
use wm_platform::Rect;

use crate::{
  models::{other_stack_tabs, WindowContainer},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  wm_state::WmState,
};

pub enum WindowPositionTarget {
  Centered,
  Coordinates(Option<i32>, Option<i32>),
}

pub fn set_window_position(
  window: WindowContainer,
  target: &WindowPositionTarget,
  state: &mut WmState,
) -> anyhow::Result<()> {
  if matches!(window.state(), WindowState::Floating(_)) {
    let placement = window.floating_placement();

    let new_placement = match target {
      WindowPositionTarget::Centered => {
        let workspace_rect =
          window.workspace().context("No workspace.")?.to_rect()?;

        // A stacked window is centered with its tab bar.
        match window.parent().and_then(|p| p.as_stack().cloned()) {
          Some(stack) => {
            let outer = stack
              .outer_rect(&placement)
              .translate_to_center(&workspace_rect);
            let content = stack.content_rect(&outer);
            placement.translate_to_coordinates(content.x(), content.y())
          }
          None => placement.translate_to_center(&workspace_rect),
        }
      }
      WindowPositionTarget::Coordinates(target_x, target_y) => {
        Rect::from_xy(
          target_x.unwrap_or(placement.x()),
          target_y.unwrap_or(placement.y()),
          placement.width(),
          placement.height(),
        )
      }
    };

    window.set_floating_placement(new_placement);

    // TODO: `has_custom_floating_placement` should be marked `true` if
    // manually positioned to be centered (e.g. via `position --centered`).
    let is_centered = matches!(target, WindowPositionTarget::Centered);
    window.set_has_custom_floating_placement(!is_centered);

    // A floating stack moves as one.
    state
      .pending_sync
      .queue_containers_to_redraw(other_stack_tabs(&window))
      .queue_container_to_redraw(window);
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_platform::LengthValue;

  use super::{set_window_position, WindowPositionTarget};
  use crate::{
    commands::{container::attach_container, window::set_window_size},
    models::{NonTilingWindow, StackContainer, Workspace},
    test_utils::mock_state,
    traits::WindowGetters,
  };

  #[test]
  fn a_floating_stack_moves_and_resizes_as_one() {
    let tabs = [
      NonTilingWindow::mock().call(),
      NonTilingWindow::mock().call(),
    ];
    let stack = StackContainer::mock().call();
    let workspace = Workspace::mock().call();
    let mut state = mock_state(vec![workspace.clone()]);
    for tab in &tabs {
      attach_container(&tab.clone().into(), &stack.clone().into(), None)
        .unwrap();
    }
    attach_container(&stack.into(), &workspace.into(), None).unwrap();
    let background_tab = tabs[1].clone();

    let position = WindowPositionTarget::Coordinates(Some(50), Some(60));
    set_window_position(
      background_tab.clone().into(),
      &position,
      &mut state,
    )
    .unwrap();
    assert_eq!(state.pending_sync.window_ids_to_redraw().len(), 2);
    assert_eq!(tabs[0].floating_placement().x(), 50);

    state.pending_sync.clear();
    let width = Some(LengthValue::from_px(900));
    set_window_size(background_tab.into(), width, None, &mut state)
      .unwrap();
    assert_eq!(state.pending_sync.window_ids_to_redraw().len(), 2);
    assert_eq!(tabs[0].floating_placement().width(), 900);
  }
}
