use anyhow::Context;
use wm_common::{VecDequeExt, WmEvent};

use super::{
  attach_container, detach_container, flatten_redundant_splits,
  set_focused_descendant,
};
use crate::{models::Container, traits::CommonGetters, wm_state::WmState};

/// Move a container to a new location in the tree. This detaches the
/// container from its current parent and attaches it to the new parent at
/// the specified index.
///
/// If this container is a tiling container, its siblings are resized on
/// detach, and the container is sized to the default tiling size with its
/// new siblings. No changes to the container's tiling size are made if
/// its parent stays the same.
///
/// This will flatten any redundant split containers after moving the
/// container, which can cause the target parent to become detached. For
/// example, in the layout V[1 H[2]] where container 1 is moved down, the
/// parent gets removed resulting in V[1 2].
pub fn move_container_within_tree(
  container_to_move: &Container,
  target_parent: &Container,
  target_index: usize,
  state: &WmState,
) -> anyhow::Result<()> {
  let ancestors = container_to_move.ancestors().collect::<Vec<_>>();
  let is_within_ancestor = ancestors.contains(target_parent);

  relocate_container(container_to_move, target_parent, target_index)?;

  // After moving the container, flatten any redundant split containers.
  // For example, in the layout V[1 H[2]] where container 1 is moved down
  // to become V[H[1 2]], this will then need to be flattened to V[1 2].
  if !is_within_ancestor {
    flatten_redundant_splits(&ancestors)?;
  }

  emit_focused_container_moved(container_to_move, state)
}

pub fn emit_focused_container_moved(
  container: &Container,
  state: &WmState,
) -> anyhow::Result<()> {
  if container.has_focus(None) {
    state.emit_event(WmEvent::FocusedContainerMoved {
      focused_container: container.to_dto()?,
    });
  }

  Ok(())
}

/// Moves a container like `move_container_within_tree`, but leaves split
/// containers as they are.
pub fn relocate_container(
  container_to_move: &Container,
  target_parent: &Container,
  target_index: usize,
) -> anyhow::Result<()> {
  // Get lowest common ancestor (LCA) between `container_to_move` and
  // `target_parent`. This could be the `target_parent` itself.
  let lowest_common_ancestor =
    lowest_common_ancestor(container_to_move, target_parent)
      .context("No common ancestor between containers.")?;

  // If the container is already a child of the target parent, then shift
  // it to the target index.
  if container_to_move.parent().context("No parent.")? == *target_parent {
    target_parent
      .borrow_children_mut()
      .shift_to_index(target_index, container_to_move.clone());

    return Ok(());
  }

  // Get ancestor of `container_to_move` that is a direct child of the LCA.
  // This could be the `container_to_move` itself.
  let container_to_move_ancestor = container_to_move
    .self_and_ancestors()
    .find(|ancestor| {
      ancestor.parent() == Some(lowest_common_ancestor.clone())
    })
    .context("Failed to get ancestor of container to move.")?;

  // Get whether the container is the last focused one in its original
  // subtree from the LCA.
  let is_focused_descendant = container_to_move
    .self_and_ancestors()
    .take_while(|ancestor| *ancestor != container_to_move_ancestor)
    .all(|ancestor| ancestor.focus_index() == 0);

  let original_focus_index = container_to_move_ancestor.focus_index();

  // Handle case where target parent is the LCA. For example, when moving a
  // container to a direct ancestor.
  if *target_parent == lowest_common_ancestor {
    detach_container(container_to_move.clone())?;
    attach_container(
      container_to_move,
      target_parent,
      Some(target_index),
    )?;

    // Ahead of the subtree it leaves only if it was focused last there.
    target_parent.borrow_child_focus_order_mut().shift_to_index(
      original_focus_index + usize::from(!is_focused_descendant),
      container_to_move.id(),
    );

    return Ok(());
  }

  // Likewise, get ancestor of `target_parent` that is a direct child of
  // the LCA.
  let target_parent_ancestor = target_parent
    .self_and_ancestors()
    .find(|ancestor| {
      ancestor.parent() == Some(lowest_common_ancestor.clone())
    })
    .context("Failed to get ancestor of target parent.")?;

  // Get whether the ancestor of `container_to_move` appears before
  // `target_parent`'s ancestor in the child focus order of the LCA.
  let is_subtree_focused =
    original_focus_index < target_parent_ancestor.focus_index();

  detach_container(container_to_move.clone())?;
  attach_container(
    &container_to_move.clone(),
    &target_parent.clone(),
    Some(target_index),
  )?;

  // Set `container_to_move` as focused descendant within target subtree if
  // its original subtree had focus more recently (even if the container is
  // not the last focused within that subtree).
  if is_subtree_focused {
    set_focused_descendant(
      container_to_move,
      Some(&target_parent_ancestor),
    );
  }

  // If the focused descendant is moved to the targets subtree, then the
  // target's ancestor should be placed before the original ancestor in
  // LCA's child focus order.
  if is_focused_descendant && is_subtree_focused {
    lowest_common_ancestor
      .borrow_child_focus_order_mut()
      .shift_to_index(original_focus_index, target_parent_ancestor.id());
  }

  Ok(())
}

/// Gets the lowest container in the tree that has both `container_a` and
/// `container_b` as descendants.
pub fn lowest_common_ancestor(
  container_a: &Container,
  container_b: &Container,
) -> Option<Container> {
  let mut ancestor_a = Some(container_a.clone());

  // Traverse upwards from container A.
  while let Some(current_ancestor_a) = ancestor_a {
    let mut ancestor_b = Some(container_b.clone());

    // Traverse upwards from container B.
    while let Some(current_ancestor_b) = ancestor_b {
      if current_ancestor_a == current_ancestor_b {
        return Some(current_ancestor_a);
      }

      ancestor_b = current_ancestor_b.parent();
    }

    ancestor_a = current_ancestor_a.parent();
  }

  None
}

#[cfg(test)]
mod tests {
  use super::move_container_within_tree;
  use crate::{
    commands::container::set_focused_descendant,
    models::{SplitContainer, TilingWindow, Workspace},
    test_utils::mock_state,
  };

  #[test]
  fn a_window_leaving_a_split_only_has_focus_if_it_had_it() {
    let [beside, unfocused, focused] =
      std::array::from_fn(|_| TilingWindow::mock().call());
    let split = SplitContainer::mock()
      .tiling_containers(vec![
        unfocused.clone().into(),
        focused.clone().into(),
      ])
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![beside.into(), split.into()])
      .call();
    let state = mock_state(vec![workspace.clone()]);
    set_focused_descendant(&focused.clone().into(), None);

    for moved in [unfocused, focused.clone()] {
      move_container_within_tree(
        &moved.into(),
        &workspace.clone().into(),
        0,
        &state,
      )
      .unwrap();
      assert_eq!(state.focused_container(), Some(focused.clone().into()));
    }
  }
}
