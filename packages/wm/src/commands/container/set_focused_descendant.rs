use wm_common::VecDequeExt;

use crate::{models::Container, traits::CommonGetters};

/// Makes `container` the most recently focused one within `ancestor`, or
/// if `None`, focuses it.
///
/// Within an ancestor, focus stays where it is unless `ancestor` has it.
pub fn set_focused_descendant(
  container: &Container,
  ancestor: Option<&Container>,
) {
  let shifted = container
    .self_and_ancestors()
    .take_while(|container| Some(container) != ancestor);

  for container in shifted {
    if let Some(parent) = container.parent() {
      parent
        .borrow_child_focus_order_mut()
        .shift_to_index(0, container.id());
    }
  }
}

#[cfg(test)]
mod tests {
  use super::set_focused_descendant;
  use crate::{
    models::{SplitContainer, TilingWindow, Workspace},
    test_utils::mock_state,
    traits::CommonGetters,
  };

  #[test]
  fn focus_within_an_ancestor_leaves_the_focused_window() {
    let [focused, first, last] =
      std::array::from_fn(|_| TilingWindow::mock().call());
    let split = SplitContainer::mock()
      .tiling_containers(vec![first.into(), last.clone().into()])
      .call();
    let state = mock_state(vec![Workspace::mock()
      .tiling_containers(vec![
        focused.clone().into(),
        split.clone().into(),
      ])
      .call()]);
    set_focused_descendant(&focused.clone().into(), None);

    set_focused_descendant(
      &last.clone().into(),
      Some(&split.clone().into()),
    );
    assert_eq!(split.child_focus_order().next(), Some(last.into()));
    assert_eq!(state.focused_container(), Some(focused.into()));
  }
}
