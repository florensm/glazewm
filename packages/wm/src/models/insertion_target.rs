use wm_common::Layout;

use crate::{
  layout::scrolling::default_column_size,
  models::{Container, TilingContainer, Workspace},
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

  /// How far its workspace was scrolled, in a scrolling layout.
  pub prev_scroll_offset: i32,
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
      prev_scroll_offset: scroll_offset(&slot),
    })
  }

  /// The place that `tile`, a window or stack out of the layout, was in
  /// before, if it was in one.
  pub fn previous_of(tile: &Container) -> Option<Self> {
    match tile {
      Container::NonTilingWindow(window) => window.insertion_target(),
      Container::Stack(stack) => stack.insertion_target(),
      _ => None,
    }
  }

  /// Another place for `tile`, in `target_parent` at `target_index`.
  ///
  /// It keeps its size if it was in `target_parent` before, i.e. `origin`
  /// is there. Otherwise it takes an even share of the room there, or the
  /// default width as a column.
  pub fn moved_to(
    target_parent: Container,
    target_index: usize,
    tile: &Container,
    origin: Option<Self>,
  ) -> Self {
    if let Some(origin) =
      origin.filter(|origin| origin.target_parent == target_parent)
    {
      return Self {
        target_index,
        ..origin
      };
    }

    let prev_tiling_size = scrolling_workspace(&target_parent)
      .map_or(1., |workspace| default_column_size(tile, workspace));

    Self {
      prev_scroll_offset: scroll_offset(&target_parent),
      target_parent,
      target_index,
      prev_tiling_size,
      prev_sibling_count: 0,
    }
  }

  /// Tiling size for a container put here, with `sibling_count` siblings,
  /// to take up the same share of the room as before.
  ///
  /// The previous size is scaled by the change in sibling count (e.g. 0.5
  /// with 1 sibling becomes 0.5 * 2/3 with 2 siblings). A column keeps its
  /// width, which isn't shared with the other columns.
  #[allow(clippy::cast_precision_loss)]
  pub fn size_among(&self, sibling_count: usize) -> f32 {
    if scrolling_workspace(&self.target_parent).is_some() {
      return self.prev_tiling_size;
    }

    self.prev_tiling_size * (self.prev_sibling_count + 1) as f32
      / (sibling_count + 1) as f32
  }

  /// `size_among` the siblings of `container`, put back into the tree.
  pub fn restored_size(&self, container: &impl TilingSizeGetters) -> f32 {
    self.size_among(container.tiling_siblings().count())
  }
}

fn scroll_offset(container: &impl CommonGetters) -> i32 {
  container.workspace().map_or(0, |ws| ws.scroll_offset())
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

/// `container` as a workspace whose children are the columns of a
/// scrolling layout, if it is one.
fn scrolling_workspace(container: &Container) -> Option<&Workspace> {
  container
    .as_workspace()
    .filter(|workspace| workspace.layout() == Layout::Scrolling)
}
