use crate::{
  layout::scrolling::column_workspace,
  models::{Container, TilingContainer},
  traits::{CommonGetters, TilingSizeGetters},
};

/// Where a tile goes in the tiling layout, e.g. where it was before it
/// left it.
#[derive(Debug, Clone)]
pub struct InsertionTarget {
  pub target_parent: Container,
  pub target_index: usize,
  pub prev_tiling_size: f32,
  pub prev_sibling_count: usize,
}

impl InsertionTarget {
  /// The place of `tile` in the layout, to put it back there once it has
  /// left.
  pub fn of(tile: &TilingContainer) -> Option<Self> {
    // The splits it is alone in are dropped as it leaves.
    let slot = own_slot(tile);

    Some(Self {
      target_parent: slot.parent()?,
      target_index: slot.index(),
      prev_tiling_size: slot.tiling_size(),
      prev_sibling_count: slot.tiling_siblings().count(),
    })
  }

  /// Tiling size for `container`, put back into the tree, to take up the
  /// same share of its parent as before.
  ///
  /// The previous size is scaled by the change in sibling count (e.g. 0.5
  /// with 1 sibling becomes 0.5 * 2/3 with 2 siblings). A column keeps its
  /// width, which isn't shared with the other columns.
  #[allow(clippy::cast_precision_loss)]
  pub fn restored_size(&self, container: &TilingContainer) -> f32 {
    if column_workspace(container).is_some() {
      return self.prev_tiling_size;
    }

    let size_scale = (self.prev_sibling_count + 1) as f32
      / (container.tiling_siblings().count() + 1) as f32;

    self.prev_tiling_size * size_scale
  }
}

/// `tile`, or the outermost of the splits that hold nothing else, which
/// have the same rect.
pub fn own_slot(tile: &TilingContainer) -> TilingContainer {
  let mut slot = tile.clone();

  while let Some(split) = slot
    .parent()
    .and_then(|parent| parent.as_split().cloned())
    .filter(|split| split.child_count() == 1)
  {
    slot = split.into();
  }

  slot
}
