use super::flatten_split_container;
use crate::{
  layout::scrolling::column_workspace,
  models::{Container, TilingContainer},
  traits::{CommonGetters, TilingDirectionGetters},
};

/// Flattens the split containers left redundant by taking a container out
/// from under `ancestors`, each the parent of the one before it.
///
/// A split that this turns the way its own parent runs stays, so that its
/// windows still share its room: in H[1 V[2 H[3 4]]], closing 2 and then 3
/// leaves 1 as it is.
pub fn flatten_redundant_splits(
  ancestors: &[Container],
) -> anyhow::Result<()> {
  // From the outside in, which has such a split dealt with before it is
  // turned. Taking one container out reaches no further up than three.
  ancestors
    .iter()
    .take(3)
    .rev()
    .try_for_each(flatten_child_split_containers)
}

/// Flattens any redundant split containers at the top-level of the given
/// parent container, leaving every window where it is.
///
/// For example:
/// ```ignore,compile_fail
/// H[1 H[V[2, 3]]] -> H[1, V[2, 3]]
/// H[1 H[2, 3]] -> H[1, 2, 3]
/// H[V[1]] -> V[1]
/// ```
pub fn flatten_child_split_containers(
  parent: &Container,
) -> anyhow::Result<()> {
  let Ok(parent) = parent.as_direction_container() else {
    return Ok(());
  };

  let tiling_children = parent.tiling_children().collect::<Vec<_>>();

  // Handle case where the parent has a single split container child, whose
  // direction it takes over. A scrolling layout's only column stays a
  // column.
  if let [TilingContainer::Split(split_child)] = tiling_children.as_slice()
  {
    let direction = split_child.tiling_direction();

    if direction == parent.tiling_direction()
      || column_workspace(split_child).is_none()
    {
      flatten_split_container(split_child.clone())?;
      parent.set_tiling_direction(direction);
    }

    return Ok(());
  }

  for child in tiling_children {
    let TilingContainer::Split(split_child) = child else {
      continue;
    };

    if split_child.tiling_direction() != parent.tiling_direction() {
      continue;
    }

    // Its only child can turn it.
    if split_child.child_count() == 1 {
      flatten_child_split_containers(&split_child.clone().into())?;
    }

    if split_child.tiling_direction() == parent.tiling_direction() {
      flatten_split_container(split_child)?;
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use wm_common::TilingDirection;

  use super::flatten_child_split_containers;
  use crate::{
    models::{
      SplitContainer, StackContainer, TilingContainer, TilingWindow,
      Workspace,
    },
    test_utils::child_ids,
    traits::{CommonGetters, TilingDirectionGetters},
  };

  fn windows<const N: usize>() -> [TilingWindow; N] {
    std::array::from_fn(|_| TilingWindow::mock().call())
  }

  fn split(
    direction: TilingDirection,
    children: Vec<TilingContainer>,
  ) -> SplitContainer {
    SplitContainer::mock()
      .tiling_direction(direction)
      .tiling_containers(children)
      .call()
  }

  fn flattened(children: Vec<TilingContainer>) -> Workspace {
    let workspace = Workspace::mock().tiling_containers(children).call();
    flatten_child_split_containers(&workspace.clone().into()).unwrap();
    workspace
  }

  #[test]
  fn windows_one_above_the_other_stay_so() {
    let [left, top, bottom] = windows();
    let rows = split(
      TilingDirection::Vertical,
      vec![top.clone().into(), bottom.clone().into()],
    );
    let nested = split(TilingDirection::Horizontal, vec![rows.into()]);

    let workspace =
      flattened(vec![left.clone().into(), nested.clone().into()]);

    assert_eq!(child_ids(&workspace), vec![left.id(), nested.id()]);
    assert_eq!(nested.tiling_direction(), TilingDirection::Vertical);
    assert_eq!(child_ids(&nested), vec![top.id(), bottom.id()]);
  }

  #[test]
  fn an_only_split_gives_its_direction() {
    for direction in
      [TilingDirection::Horizontal, TilingDirection::Vertical]
    {
      let [first, second] = windows();
      let only = split(
        direction.clone(),
        vec![first.clone().into(), second.clone().into()],
      );

      let workspace = flattened(vec![only.into()]);

      assert_eq!(child_ids(&workspace), vec![first.id(), second.id()]);
      assert_eq!(workspace.tiling_direction(), direction);
    }
  }

  #[test]
  fn a_stack_beside_the_only_split_keeps_the_direction() {
    let [tab, other_tab, window] = windows();
    let stack = StackContainer::mock()
      .tiling_containers(vec![tab.into(), other_tab.into()])
      .call();
    let column =
      split(TilingDirection::Vertical, vec![window.clone().into()]);

    let workspace =
      flattened(vec![stack.clone().into(), column.clone().into()]);

    assert_eq!(child_ids(&workspace), vec![stack.id(), column.id()]);
    assert_eq!(workspace.tiling_direction(), TilingDirection::Horizontal);
  }
}
