use wm_platform::LengthValue;

use super::set_window_size;
use crate::{
  models::WindowContainer,
  traits::{CommonGetters, PositionGetters, TilingSizeGetters},
  wm_state::WmState,
};

pub fn resize_window(
  window: &WindowContainer,
  width_delta: Option<LengthValue>,
  height_delta: Option<LengthValue>,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let window_rect = window.to_rect()?;

  let target_width = match width_delta {
    Some(delta) => {
      let parent_width = match window.as_tiling_container() {
        Ok(tiling_window) => tiling_window
          .container_to_resize(true)
          .and_then(|container| container.parent())
          .and_then(|parent| {
            parent.to_rect().ok().map(|rect| rect.width())
          })
          .and_then(|parent_width| {
            let (horizontal_gap, _) = tiling_window.inner_gaps().ok()?;

            #[allow(
              clippy::cast_possible_wrap,
              clippy::cast_possible_truncation
            )]
            Some(
              parent_width
                - horizontal_gap
                  * tiling_window.tiling_siblings().count() as i32,
            )
          }),
        _ => window.parent().and_then(|parent| {
          parent.to_rect().ok().map(|rect| rect.width())
        }),
      };

      parent_width.map(|parent_width| {
        window_rect.width() + delta.to_px(parent_width, None)
      })
    }
    _ => None,
  };

  let target_height = match height_delta {
    Some(delta) => {
      let parent_height = match window.as_tiling_container() {
        Ok(tiling_window) => tiling_window
          .container_to_resize(false)
          .and_then(|container| container.parent())
          .and_then(|parent| {
            parent.to_rect().ok().map(|rect| rect.height())
          })
          .and_then(|parent_height| {
            let (_, vertical_gap) = tiling_window.inner_gaps().ok()?;

            #[allow(
              clippy::cast_possible_wrap,
              clippy::cast_possible_truncation
            )]
            Some(
              parent_height
                - vertical_gap
                  * tiling_window.tiling_siblings().count() as i32,
            )
          }),
        _ => window.parent().and_then(|parent| {
          parent.to_rect().ok().map(|rect| rect.height())
        }),
      };

      parent_height.map(|parent_height| {
        window_rect.height() + delta.to_px(parent_height, None)
      })
    }
    _ => None,
  };

  set_window_size(
    window.clone(),
    target_width.map(LengthValue::from_px),
    target_height.map(LengthValue::from_px),
    state,
  )?;

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::TilingDirection;
  use wm_platform::LengthValue;

  use super::resize_window;
  use crate::{
    models::{SplitContainer, TilingWindow, WindowContainer, Workspace},
    test_utils::{assert_unmoved, mock_state, window_rects},
    traits::PositionGetters,
  };

  #[test]
  fn windows_side_by_side_in_a_row_only_share_their_width() {
    let [first, second, beside] =
      std::array::from_fn(|_| TilingWindow::mock().call());
    let pair = SplitContainer::mock()
      .tiling_direction(TilingDirection::Horizontal)
      .tiling_containers(vec![first.clone().into(), second.into()])
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![pair.into(), beside.clone().into()])
      .call();
    let mut state = mock_state(vec![workspace.clone()]);
    let before = window_rects(&workspace);
    let beside_rect = beside.to_rect().unwrap();
    let width = first.to_rect().unwrap().width();
    let first = WindowContainer::from(first);
    let delta = Some(LengthValue::from_px(100));

    resize_window(&first, None, delta.clone(), &mut state).unwrap();
    assert_unmoved(&workspace, &before);

    resize_window(&first, delta, None, &mut state).unwrap();
    assert_eq!(first.to_rect().unwrap().width(), width + 100);
    assert_eq!(beside.to_rect().unwrap(), beside_rect);
  }
}
