use anyhow::Context;
use wm_common::TilingDirection;
use wm_platform::Rect;

use super::scrolling;
use crate::{
  models::Container,
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters,
  },
};

/// Rect of the slot at `index` of `area`, which containers of the tiling
/// sizes `sizes` divide along `direction`, `gap` pixels apart.
///
/// Rounds where a slot starts and ends, not how long it is: lengths
/// rounded one by one don't add up, which leaves the last of many windows
/// short of the area's end or past it.
#[allow(
  clippy::cast_precision_loss,
  clippy::cast_possible_truncation,
  clippy::cast_possible_wrap
)]
pub(super) fn slot_rect(
  area: &Rect,
  direction: &TilingDirection,
  gap: i32,
  sizes: &[f32],
  index: usize,
) -> Rect {
  let area_length = match direction {
    TilingDirection::Vertical => area.height(),
    TilingDirection::Horizontal => area.width(),
  };
  let shared_length = area_length - gap * (sizes.len() as i32 - 1);

  let end_of = |count: usize| {
    let size = sizes.iter().take(count).sum::<f32>();
    (size * shared_length as f32).round() as i32
  };

  let start = end_of(index);
  let length = end_of(index + 1) - start;
  let offset = start + gap * index as i32;

  match direction {
    TilingDirection::Vertical => {
      Rect::from_xy(area.x(), area.y() + offset, area.width(), length)
    }
    TilingDirection::Horizontal => {
      Rect::from_xy(area.x() + offset, area.y(), length, area.height())
    }
  }
}

/// Rect of a tiling container, from its share of its parent's rect.
pub fn tiling_rect<T>(container: &T) -> anyhow::Result<Rect>
where
  T: TilingSizeGetters,
{
  if let Some(workspace) = scrolling::column_workspace(container) {
    return scrolling::column_rect(container, &workspace);
  }

  let parent = container.parent().context("No parent.")?;
  rect_in_parent(container, &parent.to_rect()?)
}

/// Rect of a container once `ancestor`, which it is in or is, has `rect`.
pub(super) fn rect_within(
  container: &Container,
  ancestor: &Container,
  rect: &Rect,
) -> anyhow::Result<Rect> {
  if container == ancestor {
    return Ok(rect.clone());
  }

  let parent = container
    .parent()
    .context("Container is not in its ancestor.")?;
  let parent_rect = rect_within(&parent, ancestor, rect)?;

  rect_in_parent(&container.as_tiling_container()?, &parent_rect)
}

/// Rect of a tiling container, other than a column, whose parent has
/// `parent_rect`.
fn rect_in_parent<T>(
  container: &T,
  parent_rect: &Rect,
) -> anyhow::Result<Rect>
where
  T: TilingSizeGetters,
{
  let parent = container
    .parent()
    .and_then(|parent| parent.as_direction_container().ok())
    .context("Parent does not have a tiling direction.")?;

  let direction = parent.tiling_direction();
  let (horizontal_gap, vertical_gap) = container.inner_gaps()?;
  let inner_gap = match direction {
    TilingDirection::Vertical => vertical_gap,
    TilingDirection::Horizontal => horizontal_gap,
  };

  let siblings = parent.tiling_children().collect::<Vec<_>>();
  let index = siblings
    .iter()
    .position(|sibling| sibling.id() == container.id())
    .context("Container is not in the layout.")?;
  let sizes = siblings
    .iter()
    .map(TilingSizeGetters::tiling_size)
    .collect::<Vec<_>>();

  Ok(slot_rect(parent_rect, &direction, inner_gap, &sizes, index))
}

#[cfg(test)]
mod tests {
  use wm_common::TilingDirection;
  use wm_platform::Rect;

  use super::slot_rect;
  use crate::{
    models::{Monitor, SplitContainer, TilingWindow, Workspace},
    traits::{PositionGetters, TilingSizeGetters},
  };

  #[test]
  fn any_number_of_slots_fills_the_area_to_the_pixel() {
    let area = Rect::from_xy(10, 20, 1681, 1003);

    for direction in
      [TilingDirection::Horizontal, TilingDirection::Vertical]
    {
      for count in 1..=12_u8 {
        let sizes = vec![1. / f32::from(count); count.into()];
        let rects = (0..sizes.len())
          .map(|index| slot_rect(&area, &direction, 20, &sizes, index))
          .collect::<Vec<_>>();
        let lengths = rects.iter().map(|rect| match direction {
          TilingDirection::Horizontal => rect.width(),
          TilingDirection::Vertical => rect.height(),
        });

        let covered = rects.iter().cloned().reduce(|a, b| a.union(&b));
        assert_eq!(covered, Some(area.clone()), "{count} slots");
        assert!(
          lengths.clone().max().unwrap() - lengths.min().unwrap() <= 1
        );
      }
    }
  }

  #[test]
  fn nested_splits_fill_the_workspace_in_order() {
    let left = TilingWindow::mock().call();
    let top = TilingWindow::mock().call();
    let bottom = TilingWindow::mock().call();
    let column = SplitContainer::mock()
      .tiling_direction(TilingDirection::Vertical)
      .tiling_containers(vec![top.clone().into(), bottom.clone().into()])
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![left.clone().into(), column.clone().into()])
      .call();
    let _monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    let workspace_rect = workspace.to_rect().unwrap();
    let left_rect = left.to_rect().unwrap();
    let column_rect = column.to_rect().unwrap();
    let (top_rect, bottom_rect) =
      (top.to_rect().unwrap(), bottom.to_rect().unwrap());

    assert_eq!(left_rect.x(), workspace_rect.x());
    assert_eq!(left_rect.height(), workspace_rect.height());
    assert!(column_rect.x() >= left_rect.x() + left_rect.width());
    assert_eq!(
      column_rect.x() + column_rect.width(),
      workspace_rect.x() + workspace_rect.width()
    );

    assert_eq!(top_rect.x(), column_rect.x());
    assert_eq!(top_rect.width(), column_rect.width());
    assert_eq!(top_rect.y(), column_rect.y());
    assert!(bottom_rect.y() >= top_rect.y() + top_rect.height());
    assert!((left.tiling_size() - 0.5).abs() < 1e-4);
  }
}
