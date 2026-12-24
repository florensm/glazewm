use crate::{
  layout::scrolling::{column_workspace, MIN_COLUMN_SIZE},
  models::TilingContainer,
  traits::{CommonGetters, TilingSizeGetters, MIN_TILING_SIZE},
};

pub fn resize_tiling_container(
  container_to_resize: &TilingContainer,
  target_size: f32,
) {
  // A column's width doesn't take from the other columns.
  if column_workspace(container_to_resize).is_some() {
    container_to_resize
      .set_tiling_size(target_size.clamp(MIN_COLUMN_SIZE, 1.));
    return;
  }

  let tiling_siblings =
    container_to_resize.tiling_siblings().collect::<Vec<_>>();

  // Ignore cases where the container is the only child.
  if tiling_siblings.is_empty() {
    container_to_resize.set_tiling_size(1.);
    return;
  }

  let clamped_target_size = size_among(target_size, tiling_siblings.len());

  let size_delta = clamped_target_size - container_to_resize.tiling_size();
  container_to_resize.set_tiling_size(clamped_target_size);

  grow_containers(&tiling_siblings, -size_delta);
}

/// Tiling sizes of containers of `sizes` once one of `size` is put among
/// them at `index`, which they make room for.
pub fn sizes_with(sizes: &[f32], index: usize, size: f32) -> Vec<f32> {
  if sizes.is_empty() {
    return vec![1.];
  }

  let size = size_among(size, sizes.len());
  let mut sizes = grown_sizes(sizes, -size);
  sizes.insert(index.min(sizes.len()), size);
  sizes
}

/// The closest to `size` a container can be with `sibling_count` siblings,
/// which need the minimum size each, as it does.
#[allow(clippy::cast_precision_loss)]
fn size_among(size: f32, sibling_count: usize) -> f32 {
  let max = 1. - sibling_count as f32 * MIN_TILING_SIZE;
  size.min(max).max(MIN_TILING_SIZE)
}

/// Grows `containers` by `size_delta` in total, or shrinks them if it is
/// negative.
pub(super) fn grow_containers(
  containers: &[TilingContainer],
  size_delta: f32,
) {
  let sizes = containers
    .iter()
    .map(TilingSizeGetters::tiling_size)
    .collect::<Vec<_>>();

  for (container, size) in
    containers.iter().zip(grown_sizes(&sizes, size_delta))
  {
    container.set_tiling_size(size);
  }
}

/// `sizes` grown by `size_delta` in total, or shrunk if it is negative.
///
/// Each takes a share in proportion to its size above the minimum, so
/// larger ones shrink more and none past the minimum. Sizes all at the
/// minimum already have no such proportion, and grow evenly.
fn grown_sizes(sizes: &[f32], size_delta: f32) -> Vec<f32> {
  // Below a pixel on any monitor, so only rounding is left of it.
  const NEGLIGIBLE_SIZE: f32 = 1e-4;

  let above_min = |size: &f32| (size - MIN_TILING_SIZE).max(0.);
  let total_above_min = sizes.iter().map(above_min).sum::<f32>();

  #[allow(clippy::cast_precision_loss)]
  let even_share = 1. / sizes.len() as f32;

  sizes
    .iter()
    .map(|size| {
      let share = if total_above_min > NEGLIGIBLE_SIZE {
        above_min(size) / total_above_min
      } else {
        even_share
      };
      size + share * size_delta
    })
    .collect()
}

#[cfg(test)]
mod tests {
  use super::resize_tiling_container;
  use crate::{
    commands::container::detach_container,
    models::{TilingWindow, Workspace},
    traits::TilingSizeGetters,
  };

  /// A window taking up all the room its two siblings can give, and the
  /// siblings.
  fn setup() -> (Workspace, [TilingWindow; 3]) {
    let windows = [
      TilingWindow::mock().call(),
      TilingWindow::mock().call(),
      TilingWindow::mock().call(),
    ];
    let workspace = Workspace::mock()
      .tiling_containers(
        windows.iter().map(|window| window.clone().into()).collect(),
      )
      .call();
    resize_tiling_container(&windows[0].clone().into(), 1.);

    (workspace, windows)
  }

  fn assert_sizes(windows: &[TilingWindow], expected: &[f32]) {
    let sizes = windows
      .iter()
      .map(TilingSizeGetters::tiling_size)
      .collect::<Vec<_>>();
    assert!(
      sizes
        .iter()
        .zip(expected)
        .all(|(size, expected)| (size - expected).abs() < 1e-3),
      "{sizes:?} != {expected:?}"
    );
  }

  #[test]
  fn siblings_at_the_minimum_grow_again_as_the_window_shrinks() {
    let (_workspace, windows) = setup();
    assert_sizes(&windows, &[0.98, 0.01, 0.01]);

    resize_tiling_container(&windows[0].clone().into(), 0.5);
    assert_sizes(&windows, &[0.5, 0.25, 0.25]);
  }

  #[test]
  fn siblings_at_the_minimum_share_the_room_of_a_removed_window() {
    let (_workspace, windows) = setup();

    detach_container(windows[0].clone().into()).unwrap();
    assert_sizes(&windows[1..], &[0.5, 0.5]);
  }

  #[test]
  fn the_last_window_left_at_the_minimum_takes_all_room() {
    let (_workspace, windows) = setup();
    detach_container(windows[2].clone().into()).unwrap();
    resize_tiling_container(&windows[1].clone().into(), 0.);
    assert_sizes(&windows[..2], &[0.99, 0.01]);

    detach_container(windows[0].clone().into()).unwrap();
    assert_sizes(&windows[1..2], &[1.]);
  }

  #[test]
  fn resizing_there_and_back_restores_the_siblings() {
    let (_workspace, windows) = setup();
    windows[0].set_tiling_size(0.2);
    windows[1].set_tiling_size(0.5);
    windows[2].set_tiling_size(0.3);

    resize_tiling_container(&windows[0].clone().into(), 0.6);
    resize_tiling_container(&windows[0].clone().into(), 0.2);
    assert_sizes(&windows, &[0.2, 0.5, 0.3]);
  }
}
