use std::collections::VecDeque;

use anyhow::Context;
use wm_common::TilingDirection;

use crate::{
  layout::scrolling::{column_workspace, hand_over_column},
  models::{Container, SplitContainer},
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters,
  },
};

/// Flattens the split containers that hold nothing but `container`, which
/// can be several nested in each other.
pub fn flatten_splits_of_only_child(
  container: &Container,
) -> anyhow::Result<()> {
  while let Some(split) = container
    .parent()
    .and_then(|parent| parent.as_split().cloned())
    .filter(|split| split.child_count() == 1)
  {
    flatten_split_container(split)?;
  }

  Ok(())
}

/// Removes a split container from the tree and moves its children
/// into the parent container.
///
/// The children will be resized to fit the size of the split container.
/// One running the way its parent does leaves every window where it is.
#[allow(clippy::needless_pass_by_value)]
pub fn flatten_split_container(
  split_container: SplitContainer,
) -> anyhow::Result<()> {
  let parent = split_container.parent().context("No parent.")?;
  let children = split_container.children();

  if children.len() == 1 {
    hand_over_column(&split_container, children[0].id());
  }

  let (child_scale, sibling_scale) = merge_scales(&split_container)
    .unwrap_or((split_container.tiling_size(), 1.));

  for sibling in split_container.tiling_siblings() {
    sibling.set_tiling_size(sibling.tiling_size() * sibling_scale);
  }

  let updated_children = children.into_iter().inspect(|child| {
    *child.borrow_parent_mut() = Some(parent.clone());

    if let Ok(tiling_child) = child.as_tiling_container() {
      tiling_child
        .set_tiling_size(tiling_child.tiling_size() * child_scale);
    }
  });

  let index = split_container.index();
  let focus_index = split_container.focus_index();

  // Insert child at its original index in the parent.
  for (child_index, child) in updated_children.enumerate() {
    parent
      .borrow_children_mut()
      .insert(index + child_index, child);
  }

  // Insert child at its original focus index in the parent.
  for (child_focus_index, child_id) in split_container
    .borrow_child_focus_order()
    .iter()
    .enumerate()
  {
    parent
      .borrow_child_focus_order_mut()
      .insert(focus_index + child_focus_index, *child_id);
  }

  // Remove the split container from the tree.
  parent
    .borrow_children_mut()
    .retain(|c| c.id() != split_container.id());

  parent
    .borrow_child_focus_order_mut()
    .retain(|id| *id != split_container.id());

  *split_container.borrow_parent_mut() = None;
  *split_container.borrow_children_mut() = VecDeque::new();

  Ok(())
}

/// Factors for the sizes of `split`'s children and of its siblings that
/// keep them all where they are as the children join the siblings.
///
/// The gaps between the children, until then part of the split's share,
/// come out of what all of them share from then on. The whole row would
/// shift by a few pixels without this.
///
/// Returns `None` if the split doesn't run the way its parent does, or
/// without a rect to go by.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
fn merge_scales(split: &SplitContainer) -> Option<(f32, f32)> {
  let parent = split.parent()?.as_direction_container().ok()?;
  let direction = split.tiling_direction();

  if parent.tiling_direction() != direction
    || column_workspace(split).is_some()
  {
    return None;
  }

  let rect = parent.to_rect().ok()?;
  let (horizontal_gap, vertical_gap) = split.inner_gaps().ok()?;
  let (length, gap) = match direction {
    TilingDirection::Horizontal => (rect.width(), horizontal_gap),
    TilingDirection::Vertical => (rect.height(), vertical_gap),
  };
  let gaps = |count: usize| gap as f32 * count.saturating_sub(1) as f32;

  let sibling_count = split.tiling_siblings().count();
  let shared_before = length as f32 - gaps(sibling_count + 1);
  let own_gaps = gaps(split.child_count());
  let shared_after = shared_before - own_gaps;
  let own_length = split.tiling_size() * shared_before - own_gaps;

  (shared_after > 0. && own_length > 0.)
    .then_some((own_length / shared_after, shared_before / shared_after))
}

#[cfg(test)]
mod tests {
  use wm_common::TilingDirection;

  use super::flatten_split_container;
  use crate::{
    commands::container::resize_tiling_container,
    models::{Monitor, SplitContainer, Workspace},
    test_utils::{
      assert_unmoved, mock_gapped_window, mock_inner_gaps, window_rects,
    },
    traits::CommonGetters,
  };

  #[test]
  fn a_split_running_as_its_parent_does_flattens_in_place() {
    for direction in
      [TilingDirection::Horizontal, TilingDirection::Vertical]
    {
      let windows =
        std::array::from_fn::<_, 5, _>(|_| mock_gapped_window());
      let [first, second, third, fourth, last] = windows;
      let split = SplitContainer::mock()
        .tiling_direction(direction.clone())
        .gaps_config(mock_inner_gaps())
        .tiling_containers(vec![
          second.clone().into(),
          third.into(),
          fourth.into(),
        ])
        .call();
      let workspace = Workspace::mock()
        .tiling_direction(direction)
        .gaps_config(mock_inner_gaps())
        .tiling_containers(vec![
          first.into(),
          split.clone().into(),
          last.into(),
        ])
        .call();
      let _monitor =
        Monitor::mock().workspaces(vec![workspace.clone()]).call();
      resize_tiling_container(&second.into(), 0.5);
      resize_tiling_container(&split.clone().into(), 0.6);

      let before = window_rects(&workspace);
      flatten_split_container(split).unwrap();

      assert_eq!(workspace.tiling_children().count(), 5);
      assert_unmoved(&workspace, &before);
    }
  }
}
