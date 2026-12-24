use anyhow::Context;

use super::{
  flatten_splits_of_only_child, flatten_stack_container, grow_containers,
};
use crate::{
  layout::scrolling::column_workspace,
  models::Container,
  traits::{CommonGetters, TilingSizeGetters},
};

/// Removes a container from the tree.
///
/// If the container is a tiling container, the siblings will be resized to
/// fill the freed up space. Will flatten empty parent split containers.
#[allow(clippy::needless_pass_by_value)]
pub fn detach_container(child_to_remove: Container) -> anyhow::Result<()> {
  // All tabs of a stack share its rect, so removing one leaves the stack's
  // size, and thereby the rest of the layout, untouched. A stack that is
  // redundant afterwards is replaced by its remaining window, which takes
  // over the stack's whole slot.
  if let Some(stack) = child_to_remove
    .parent()
    .and_then(|parent| parent.as_stack().cloned())
  {
    let was_tiling = stack.is_tiling();

    stack
      .borrow_children_mut()
      .retain(|c| c.id() != child_to_remove.id());

    stack
      .borrow_child_focus_order_mut()
      .retain(|id| *id != child_to_remove.id());

    *child_to_remove.borrow_parent_mut() = None;

    if !stack.has_children() {
      if was_tiling {
        return detach_container(stack.into());
      }

      // Empty, the stack would count as tiling, but it held non-tiling
      // windows and so has no tiling slot to give back.
      let parent = stack.parent().context("No parent.")?;
      parent
        .borrow_children_mut()
        .retain(|c| c.id() != stack.id());
      parent
        .borrow_child_focus_order_mut()
        .retain(|id| *id != stack.id());
      *stack.borrow_parent_mut() = None;

      return Ok(());
    }

    if stack.is_redundant_with(stack.child_count()) {
      flatten_stack_container(stack)?;
    }

    return Ok(());
  }

  // Flatten the split containers that'll be empty after removing the
  // child.
  flatten_splits_of_only_child(&child_to_remove)?;

  let parent = child_to_remove.parent().context("No parent.")?;
  let is_column = column_workspace(&child_to_remove).is_some();

  parent
    .borrow_children_mut()
    .retain(|c| c.id() != child_to_remove.id());

  parent
    .borrow_child_focus_order_mut()
    .retain(|id| *id != child_to_remove.id());

  *child_to_remove.borrow_parent_mut() = None;

  // Resize the siblings if it is a tiling container. The other columns of
  // a scrolling layout keep their widths.
  if let (Ok(child_to_remove), false) =
    (child_to_remove.as_tiling_container(), is_column)
  {
    let tiling_siblings = parent.tiling_children().collect::<Vec<_>>();

    grow_containers(&tiling_siblings, child_to_remove.tiling_size());
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::TilingDirection;

  use super::detach_container;
  use crate::{
    models::{SplitContainer, TilingWindow, Workspace},
    test_utils::child_ids,
    traits::{CommonGetters, TilingSizeGetters},
  };

  #[test]
  fn splits_nested_around_the_only_window_go_with_it() {
    let (left, right) =
      (TilingWindow::mock().call(), TilingWindow::mock().call());
    let inner = SplitContainer::mock()
      .tiling_containers(vec![right.clone().into()])
      .call();
    let outer = SplitContainer::mock()
      .tiling_direction(TilingDirection::Vertical)
      .tiling_containers(vec![inner.into()])
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![left.clone().into(), outer.into()])
      .call();

    detach_container(right.into()).unwrap();

    assert_eq!(child_ids(&workspace), vec![left.id()]);
    assert!((left.tiling_size() - 1.).abs() < 1e-4);
  }
}
