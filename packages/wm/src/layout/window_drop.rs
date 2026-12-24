//! Where a dragged window lands when it is dropped back into tiling.
//!
//! Decided in one place for both the drop itself and the indicator shown
//! during the drag, so the indicator always shows what the drop does.

use anyhow::Context;
use wm_common::{GapsConfig, Layout, TilingDirection};
use wm_platform::{Point, Rect};

use super::{
  geometry::{rect_within, slot_rect},
  scrolling::{column_of, column_rect_after_drop, StripSlot, ViewRequest},
};
use crate::{
  commands::container::{sizes_with, wrap_in_container},
  models::{
    own_slot, Container, InsertionTarget, NonTilingWindow, SplitContainer,
    StackContainer, TilingContainer, Workspace,
  },
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters, WindowGetters,
  },
  wm_state::WmState,
};

/// Width, in logical pixels, of the band along a tile's edges where a
/// window goes beside everything that has the edge in common, e.g. the
/// whole split the tile is in, rather than beside the tile alone.
const OUTER_BAND: f32 = 40.;

/// How far, in logical pixels, a window can be dragged and still go back
/// to its place, so that a nudge leaves the layout as it was.
const RETURN_DISTANCE: f32 = 40.;

/// Where a dragged tile (a window, or its whole stack) goes when it's
/// dropped back into tiling.
///
/// Refers to containers rather than indices, so that it stays valid while
/// the tile is put back into the tree.
#[derive(Clone, Debug)]
pub struct WindowDrop {
  pub workspace: Workspace,
  pub place: DropPlace,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropPlace {
  /// Back to the place it was dragged from.
  Back,

  /// Into the workspace, which has no tiles.
  Into,

  /// Beside `target` in its parent.
  Beside {
    target: TilingContainer,
    position: DropPosition,
  },

  /// On one side of `target`'s slot, which the two share from then on.
  Split {
    target: TilingContainer,
    position: DropPosition,
  },

  /// Along a whole side of the workspace, across the direction its tiles
  /// run in, with all of them on the other side.
  Edge { position: DropPosition },
}

/// Side of a container that a window is dropped on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropPosition {
  Top,
  Bottom,
  Left,
  Right,
}

impl DropPosition {
  /// The side of a container at its start or end along `direction`.
  fn along(direction: &TilingDirection, is_before: bool) -> Self {
    match (direction, is_before) {
      (TilingDirection::Horizontal, true) => Self::Left,
      (TilingDirection::Horizontal, false) => Self::Right,
      (TilingDirection::Vertical, true) => Self::Top,
      (TilingDirection::Vertical, false) => Self::Bottom,
    }
  }

  /// Whether the window goes before the container it's dropped on.
  pub fn is_before(self) -> bool {
    matches!(self, Self::Top | Self::Left)
  }

  /// Direction the window and the container it's dropped on run in.
  pub fn direction(self) -> TilingDirection {
    match self {
      Self::Left | Self::Right => TilingDirection::Horizontal,
      Self::Top | Self::Bottom => TilingDirection::Vertical,
    }
  }
}

/// What dragging `window` moves: its whole stack if it is in one, or else
/// the window alone.
pub fn dragged_tile(window: &NonTilingWindow) -> Container {
  window
    .parent()
    .filter(|parent| parent.as_stack().is_some())
    .unwrap_or_else(|| window.clone().into())
}

/// The workspace a window dropped at `point` goes to: the one displayed
/// under `point`, or else the window's own.
pub fn drop_workspace(
  window: &NonTilingWindow,
  point: &Point,
  state: &WmState,
) -> Option<Workspace> {
  state
    .monitor_at_point(point)
    .and_then(|monitor| monitor.displayed_workspace())
    .or_else(|| window.workspace())
}

/// Gets where `window`, being dragged as a temporary floating window,
/// goes when dropped at `point`.
///
/// Returns `None` if there's no workspace to drop it on.
pub fn window_drop(
  window: &NonTilingWindow,
  point: &Point,
  state: &WmState,
) -> anyhow::Result<Option<WindowDrop>> {
  if let Some(workspace) = workspace_of_near_place(window) {
    return Ok(Some(WindowDrop {
      workspace,
      place: DropPlace::Back,
    }));
  }

  drop_workspace(window, point, state)
    .map(|workspace| window_drop_on(workspace, point))
    .transpose()
}

/// Gets where a window goes when dropped at `point` on `workspace`,
/// displayed or not: its containers are where its layout puts them either
/// way.
pub fn window_drop_on(
  workspace: Workspace,
  point: &Point,
) -> anyhow::Result<WindowDrop> {
  let place = match nearest_tile(&workspace, point)? {
    None => DropPlace::Into,
    Some(tile) if workspace.layout() == Layout::Scrolling => {
      place_on_strip(&tile, point)?
    }
    Some(tile) => {
      let scale_factor =
        workspace.monitor().map_or(1., |m| m.scale_factor());
      place_among_splits(&tile, point, scale_factor)?
    }
  };

  Ok(WindowDrop { workspace, place })
}

/// The workspace of the place `window` was dragged from, if it is so near
/// there that dropping it puts it back.
///
/// Wherever the mouse is: the OS moves the window of a cancelled drag back
/// without it.
fn workspace_of_near_place(window: &NonTilingWindow) -> Option<Workspace> {
  let origin = InsertionTarget::previous_of(&dragged_tile(window))?;
  let workspace = origin.target_parent.workspace()?;
  let scale_factor = workspace.monitor()?.scale_factor();

  let start = window.active_drag()?.initial_position.center_point();
  let center = window.native_properties().frame.center_point();

  (center.distance_between(&start) < RETURN_DISTANCE * scale_factor)
    .then_some(workspace)
}

/// The tile of `workspace` at `point`, or else the closest to it.
fn nearest_tile(
  workspace: &Workspace,
  point: &Point,
) -> anyhow::Result<Option<TilingContainer>> {
  let mut nearest: Option<(f32, TilingContainer)> = None;

  for tile in workspace.tiles() {
    let distance = tile.to_rect()?.distance_to_point(point);
    if nearest.as_ref().is_none_or(|(least, _)| distance < *least) {
      nearest = Some((distance, tile));
    }
  }

  Ok(nearest.map(|(_, tile)| tile))
}

/// Gets where a window dropped at `point` goes in a layout of splits,
/// with `tile` the nearest to it.
///
/// The outer thirds of the tile, in the direction its container runs in,
/// are for beside it, and the middle for sharing its slot, on either side
/// across that direction. Along its edges are the places beside the
/// containers around it.
fn place_among_splits(
  tile: &TilingContainer,
  point: &Point,
  scale_factor: f32,
) -> anyhow::Result<DropPlace> {
  let rect = tile.to_rect()?;
  let slot = own_slot(tile);

  #[allow(clippy::cast_possible_truncation)]
  let band = (OUTER_BAND * scale_factor) as i32;
  if let Some(place) = place_around(&slot, &rect, point, band) {
    return Ok(place);
  }

  let direction = parent_direction(&slot).context("No parent.")?;
  if let Some(position) = outer_third(&rect, point, &direction) {
    return Ok(DropPlace::Beside {
      target: slot,
      position,
    });
  }

  let position = nearer_side(&rect, point, &direction.inverse());
  Ok(place_within(tile, slot, position))
}

/// Gets where a window dropped at `point` goes in a scrolling layout, with
/// `tile` the nearest to it.
///
/// It becomes a column of its own, on the nearer side of the tile's
/// column, unless dropped on the top or bottom third of a row away from
/// the column's sides: that joins the column, above or below the row.
fn place_on_strip(
  tile: &TilingContainer,
  point: &Point,
) -> anyhow::Result<DropPlace> {
  let (column, _) =
    column_of(&tile.as_container()).context("Tile is not in a column.")?;
  let column_rect = column.to_rect()?;

  // Any column but a vertical split is a single row, which keeps
  // horizontal splits out of columns.
  let row = tile
    .self_and_ancestors()
    .take_while(|ancestor| ancestor.id() != column.id())
    .filter_map(|ancestor| ancestor.as_tiling_container().ok())
    .last()
    .filter(|row| parent_direction(row) == Some(TilingDirection::Vertical))
    .unwrap_or_else(|| column.clone());

  let horizontal = TilingDirection::Horizontal;
  let joined_side =
    if outer_third(&column_rect, point, &horizontal).is_none() {
      outer_third(&row.to_rect()?, point, &TilingDirection::Vertical)
    } else {
      None
    };

  Ok(match joined_side {
    Some(position) => place_within(&row, column, position),
    None => DropPlace::Beside {
      target: column,
      position: nearer_side(&column_rect, point, &horizontal),
    },
  })
}

/// The place on the `position` side of `container` within `slot`, which it
/// is in or is: beside it in the split of that direction it is in there,
/// or else in one made for the two.
fn place_within(
  container: &TilingContainer,
  slot: TilingContainer,
  position: DropPosition,
) -> DropPlace {
  let beside = container
    .self_and_ancestors()
    .take_while(|ancestor| ancestor.id() != slot.id())
    .filter_map(|ancestor| ancestor.as_tiling_container().ok())
    .find(|ancestor| {
      parent_direction(ancestor) == Some(position.direction())
    });

  match beside {
    Some(target) => DropPlace::Beside { target, position },
    None => DropPlace::Split {
      target: slot,
      position,
    },
  }
}

/// The place beside the containers around `slot`, a tile at `rect`, if
/// `point` is within `band` of an edge that they have in common with it.
///
/// The outermost container goes by the part of the band nearest the edge.
fn place_around(
  slot: &TilingContainer,
  rect: &Rect,
  point: &Point,
  band: i32,
) -> Option<DropPlace> {
  let horizontal_band = band.min(rect.width() / 6);
  let vertical_band = band.min(rect.height() / 6);

  // A window dragged by its title bar has the cursor just inside the top
  // edge of the tiles it passes, so there only going past it counts.
  let edges = [
    (DropPosition::Left, point.x - rect.left, horizontal_band),
    (DropPosition::Right, rect.right - point.x, horizontal_band),
    (DropPosition::Bottom, rect.bottom - point.y, vertical_band),
    (DropPosition::Top, point.y - rect.top, 0),
  ];

  edges
    .into_iter()
    .filter(|(_, depth, band)| depth <= band)
    .filter_map(|(position, depth, band)| {
      let mut places = places_around(slot, position);
      let count = i32::try_from(places.len()).ok()?;

      let from_edge = if band > 0 {
        (depth.max(0) * count / band).min(count - 1)
      } else {
        0
      };
      let index = usize::try_from(count - 1 - from_edge).ok()?;

      (index < places.len()).then(|| (depth, places.swap_remove(index)))
    })
    .min_by_key(|(depth, _)| *depth)
    .map(|(_, place)| place)
}

/// The places on the `position` side of the containers around `slot` that
/// have that edge in common with it, from the inside out.
fn places_around(
  slot: &TilingContainer,
  position: DropPosition,
) -> Vec<DropPlace> {
  let mut places = Vec::new();
  let mut container = slot.clone();

  while let Some(parent) = container
    .parent()
    .and_then(|parent| parent.as_direction_container().ok())
  {
    let is_across = parent.tiling_direction() != position.direction();
    let is_at_edge = is_across
      || if position.is_before() {
        parent.tiling_children().next().as_ref() == Some(&container)
      } else {
        parent.tiling_children().last().as_ref() == Some(&container)
      };

    if !is_at_edge {
      break;
    }

    let Ok(split) = parent.as_tiling_container() else {
      // Its only child has the whole side already.
      if is_across && parent.tiling_children().nth(1).is_some() {
        places.push(DropPlace::Edge { position });
      }
      break;
    };

    if parent_direction(&split) == Some(position.direction()) {
      places.push(DropPlace::Beside {
        target: split.clone(),
        position,
      });
    }
    container = split;
  }

  places
}

fn parent_direction(
  container: &TilingContainer,
) -> Option<TilingDirection> {
  container
    .parent()
    .and_then(|parent| parent.as_direction_container().ok())
    .map(|parent| parent.tiling_direction())
}

/// The side of `rect` along `direction` whose third `point` is in, or
/// past, or `None` in the middle third.
fn outer_third(
  rect: &Rect,
  point: &Point,
  direction: &TilingDirection,
) -> Option<DropPosition> {
  let (offset, length) = match direction {
    TilingDirection::Horizontal => (point.x - rect.left, rect.width()),
    TilingDirection::Vertical => (point.y - rect.top, rect.height()),
  };

  let is_before = offset * 3 < length;
  let is_after = offset * 3 > length * 2;
  (is_before || is_after)
    .then(|| DropPosition::along(direction, is_before))
}

/// The side of `rect` along `direction` that `point` is nearer to.
fn nearer_side(
  rect: &Rect,
  point: &Point,
  direction: &TilingDirection,
) -> DropPosition {
  let center = rect.center_point();
  let is_before = match direction {
    TilingDirection::Horizontal => point.x < center.x,
    TilingDirection::Vertical => point.y < center.y,
  };

  DropPosition::along(direction, is_before)
}

impl WindowDrop {
  /// Makes room in the tree for `tile`, and gets where to put it.
  pub fn make_room(
    &self,
    tile: &Container,
    gaps: &GapsConfig,
  ) -> anyhow::Result<Option<InsertionTarget>> {
    let workspace = &self.workspace;

    match &self.place {
      DropPlace::Split { target, position } => {
        let split =
          SplitContainer::new(position.direction(), gaps.clone());
        let parent = target.parent().context("No parent.")?;
        wrap_in_container(&split, &parent, std::slice::from_ref(target))?;

        beside(target, *position, tile, None).map(Some)
      }
      DropPlace::Edge { position } => {
        let split =
          SplitContainer::new(workspace.tiling_direction(), gaps.clone());
        let others = workspace.tiling_children().collect::<Vec<_>>();
        wrap_in_container(&split, &workspace.clone().into(), &others)?;
        workspace.set_tiling_direction(position.direction());

        beside(&split.into(), *position, tile, None).map(Some)
      }
      _ => self.insertion_target(tile),
    }
  }

  /// How the drop has a scrolling layout's view move, other than by its
  /// usual rules.
  pub fn view_request(&self, tile: &Container) -> Option<ViewRequest> {
    match self.place {
      DropPlace::Back => {
        InsertionTarget::previous_of(tile).map(|origin| {
          ViewRequest::ScrollTo {
            offset: origin.prev_scroll_offset,
          }
        })
      }
      _ => None,
    }
  }

  /// Rect that `tile` gets once dropped, when the tiles around it have
  /// made room for it and a scrolling layout's view has moved to show it.
  pub fn landing_rect(&self, tile: &Container) -> anyhow::Result<Rect> {
    let workspace: Container = self.workspace.clone().into();

    // A slot shared with others is halved.
    let shared = match &self.place {
      DropPlace::Split { target, position } => {
        Some((target.clone().into(), *position))
      }
      DropPlace::Edge { position } => Some((workspace.clone(), *position)),
      _ => None,
    };
    if let Some((shared, position)) = shared {
      return self.slot_after(
        &shared,
        &position.direction(),
        &[0.5, 0.5],
        usize::from(!position.is_before()),
        tile,
      );
    }

    let insertion = self
      .insertion_target(tile)?
      .context("Its place is no longer there.")?;
    let Ok(parent) = insertion.target_parent.as_direction_container()
    else {
      // Back into a stack, as a tab.
      return self.rect_after(&insertion.target_parent, tile);
    };

    let sizes = parent
      .tiling_children()
      .map(|sibling| sibling.tiling_size())
      .collect::<Vec<_>>();
    let size = insertion.size_among(sizes.len());
    let index = parent
      .children()
      .iter()
      .filter(|child| child.id() != tile.id())
      .take(insertion.target_index)
      .filter(|child| child.as_tiling_container().is_ok())
      .count();

    if insertion.target_parent == workspace
      && self.workspace.layout() == Layout::Scrolling
    {
      return self.column_after(&StripSlot::New { index, size }, tile);
    }

    self.slot_after(
      &insertion.target_parent,
      &parent.tiling_direction(),
      &sizes_with(&sizes, index, size),
      index,
      tile,
    )
  }

  /// Where in the tree `tile` goes, unless a split is to be made for it.
  fn insertion_target(
    &self,
    tile: &Container,
  ) -> anyhow::Result<Option<InsertionTarget>> {
    let origin = InsertionTarget::previous_of(tile);

    Ok(match &self.place {
      DropPlace::Back => origin,
      DropPlace::Into => Some(InsertionTarget::moved_to(
        self.workspace.clone().into(),
        self.workspace.child_count(),
        tile,
        origin,
      )),
      DropPlace::Beside { target, position } => {
        Some(beside(target, *position, tile, origin)?)
      }
      DropPlace::Split { .. } | DropPlace::Edge { .. } => None,
    })
  }

  /// Rect of the slot at `index` of `container`, once `tile` is dropped in
  /// it and it is divided along `direction` into `sizes`.
  fn slot_after(
    &self,
    container: &Container,
    direction: &TilingDirection,
    sizes: &[f32],
    index: usize,
    tile: &Container,
  ) -> anyhow::Result<Rect> {
    let (horizontal_gap, vertical_gap) = self.workspace.inner_gaps()?;
    let gap = match direction {
      TilingDirection::Horizontal => horizontal_gap,
      TilingDirection::Vertical => vertical_gap,
    };

    let rect = self.rect_after(container, tile)?;
    Ok(slot_rect(&rect, direction, gap, sizes, index))
  }

  /// Rect of `container`, once `tile` is dropped in it.
  fn rect_after(
    &self,
    container: &Container,
    tile: &Container,
  ) -> anyhow::Result<Rect> {
    match column_of(container) {
      Some((column, _)) => {
        let slot = StripSlot::In(column.clone());
        let column_rect = self.column_after(&slot, tile)?;
        rect_within(container, &column.into(), &column_rect)
      }
      None => rect_within(
        container,
        &self.workspace.clone().into(),
        &self.workspace_after()?,
      ),
    }
  }

  /// Rect of the column at `slot`, once `tile` is dropped in it.
  fn column_after(
    &self,
    slot: &StripSlot,
    tile: &Container,
  ) -> anyhow::Result<Rect> {
    column_rect_after_drop(
      tile,
      slot,
      &self.workspace,
      &self.workspace_after()?,
      self.view_request(tile),
    )
  }

  /// Rect of the workspace once it has one more tile, which its outer gaps
  /// go by.
  fn workspace_after(&self) -> anyhow::Result<Rect> {
    if self.workspace.tiles().next().is_some() {
      self.workspace.multi_window_rect()
    } else {
      self.workspace.to_rect()
    }
  }
}

/// Where in the tree `tile` goes to be beside `target`.
fn beside(
  target: &TilingContainer,
  position: DropPosition,
  tile: &Container,
  origin: Option<InsertionTarget>,
) -> anyhow::Result<InsertionTarget> {
  Ok(InsertionTarget::moved_to(
    target.parent().context("No parent.")?,
    index_beside(tile, target, position.is_before()),
    tile,
    origin,
  ))
}

/// Index among `anchor`'s siblings right before or after `anchor`, once
/// `moved` has left its current place.
fn index_beside(
  moved: &Container,
  anchor: &TilingContainer,
  is_before: bool,
) -> usize {
  let index = anchor.index() + usize::from(!is_before);

  // It is taken out before it is put in again, which shifts everything
  // after it.
  let is_earlier_sibling =
    moved.parent() == anchor.parent() && moved.index() < anchor.index();

  index - usize::from(is_earlier_sibling)
}

/// The stack that `window`, being dragged, joins when dropped at `point`:
/// the one whose tab bar is seen there.
///
/// None for a window that is exactly where the drag started, as the OS
/// puts it for a cancelled one.
pub fn stack_drop(
  window: &NonTilingWindow,
  point: &Point,
  state: &WmState,
) -> Option<StackContainer> {
  let is_cancelled = window.active_drag().is_some_and(|drag| {
    drag.initial_position == window.native_properties().frame
  });
  if is_cancelled {
    return None;
  }

  let own_tile = dragged_tile(window);
  let monitor = state.monitor_at_point(point).map(|monitor| monitor.id());

  // However far a strip reaches, its columns are only seen on their own
  // monitor.
  let is_seen_there = |stack: &StackContainer| {
    stack.workspace().is_some_and(|ws| ws.is_displayed())
      && (column_of(&stack.clone().into()).is_none()
        || stack.monitor().map(|monitor| monitor.id()) == monitor)
  };

  state
    .root_container
    .descendants()
    .filter_map(|container| container.as_stack().cloned())
    .filter(|stack| {
      stack.id() != own_tile.id()
        && stack.shows_tab_bar()
        && is_seen_there(stack)
    })
    .find(|stack| {
      stack.to_rect().is_ok_and(|rect| {
        rect.contains_point(point)
          && !stack.content_rect(&rect).contains_point(point)
      })
    })
}

/// Rect that `stack` gets once `tile` is dropped on its tab bar, when a
/// scrolling layout's view has moved to show it.
pub fn stack_rect_after(
  stack: &StackContainer,
  tile: &Container,
) -> anyhow::Result<Rect> {
  let container: Container = stack.clone().into();
  let Some((column, workspace)) = column_of(&container) else {
    return stack.to_rect();
  };

  let slot = StripSlot::In(column.clone());
  let workspace_rect = workspace.to_rect()?;
  let column_rect = column_rect_after_drop(
    tile,
    &slot,
    &workspace,
    &workspace_rect,
    None,
  )?;

  rect_within(&container, &column.into(), &column_rect)
}

#[cfg(test)]
mod tests {
  use std::mem::ManuallyDrop;

  use wm_common::Layout;
  use wm_platform::Point;

  use super::{
    window_drop_on, DropPlace,
    DropPosition::{self, Bottom, Left, Right, Top},
  };
  use crate::{
    models::{Monitor, SplitContainer, TilingContainer, Workspace},
    test_utils::{
      mock_gapped_column as column, mock_gapped_window as window,
      mock_inner_gaps,
    },
    wm_state::WmState,
  };

  /// A workspace of `tiles`, 1680 by 1000 with 20px between them, and the
  /// state it is in. That is never dropped, which would restore its mock
  /// windows via Win32 calls.
  fn workspace(
    layout: Layout,
    tiles: Vec<TilingContainer>,
  ) -> (Workspace, ManuallyDrop<WmState>) {
    let workspace = Workspace::mock()
      .layout(layout)
      .gaps_config(mock_inner_gaps())
      .tiling_containers(tiles)
      .call();
    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    (workspace, ManuallyDrop::new(WmState::mock(vec![monitor])))
  }

  /// Checks where windows dropped at points on `workspace` go.
  fn assert_places(
    workspace: &Workspace,
    places: impl IntoIterator<Item = ((i32, i32), DropPlace)>,
  ) {
    for ((x, y), expected) in places {
      let drop = window_drop_on(workspace.clone(), &Point { x, y });
      assert_eq!(drop.unwrap().place, expected, "at ({x}, {y})");
    }
  }

  fn beside(
    target: &(impl Clone + Into<TilingContainer>),
    position: DropPosition,
  ) -> DropPlace {
    let target = target.clone().into();
    DropPlace::Beside { target, position }
  }

  fn split(
    target: &(impl Clone + Into<TilingContainer>),
    position: DropPosition,
  ) -> DropPlace {
    let target = target.clone().into();
    DropPlace::Split { target, position }
  }

  fn edge(position: DropPosition) -> DropPlace {
    DropPlace::Edge { position }
  }

  #[test]
  fn a_tile_has_its_sides_for_beside_it_and_its_middle_to_share() {
    let (first, second) = (window(), window());
    let (workspace, _state) = workspace(
      Layout::Split,
      vec![first.clone().into(), second.clone().into()],
    );

    // The second is at 850..1680, so its thirds are 277px wide.
    assert_places(
      &workspace,
      [
        ((900, 500), beside(&second, Left)),
        ((1650, 500), beside(&second, Right)),
        ((1265, 300), split(&second, Top)),
        ((1265, 700), split(&second, Bottom)),
        // As with a window dragged by its title bar along the top.
        ((1265, 4), split(&second, Top)),
        // In the gap, and past the workspace.
        ((845, 500), beside(&second, Left)),
        ((-50, 500), beside(&first, Left)),
      ],
    );
  }

  #[test]
  fn an_edge_that_tiles_share_is_for_beside_all_of_them() {
    let (left, top) = (window(), window());
    let (inner_left, inner_right) = (window(), window());
    let row = SplitContainer::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![
        inner_left.into(),
        inner_right.clone().into(),
      ])
      .call();
    let right = column(vec![top.clone().into(), row.clone().into()]);
    let (workspace, _state) =
      workspace(Layout::Split, vec![left.into(), right.clone().into()]);

    assert_places(
      &workspace,
      [
        // The sides of the top right window are the column's too.
        ((860, 245), beside(&right, Left)),
        ((1670, 245), beside(&right, Right)),
        // Further in, they are its own.
        ((950, 245), split(&top, Left)),
        // The bottom is the workspace's first, then the row's.
        ((1470, 995), edge(Bottom)),
        ((1470, 970), beside(&row, Bottom)),
        ((1470, 800), split(&inner_right, Bottom)),
        // The top is the workspace's only once past it.
        ((1265, 5), beside(&top, Top)),
        ((1265, -5), edge(Top)),
      ],
    );
  }

  #[test]
  fn a_tile_alone_in_a_split_shares_that() {
    let (first, second) = (window(), window());
    let prepared = column(vec![second.clone().into()]);
    let (workspace, _state) = workspace(
      Layout::Split,
      vec![first.into(), prepared.clone().into()],
    );

    assert_places(
      &workspace,
      [
        ((900, 500), beside(&prepared, Left)),
        ((1265, 300), beside(&second, Top)),
        ((1265, 700), beside(&second, Bottom)),
      ],
    );
  }

  #[test]
  fn a_scrolling_column_is_only_joined_right_above_or_below_a_row() {
    let (first, top, bottom) = (window(), window(), window());
    let second = column(vec![top.clone().into(), bottom.clone().into()]);
    let (workspace, _state) = workspace(
      Layout::Scrolling,
      vec![first.clone().into(), second.clone().into()],
    );

    // Columns at 0..830 and 850..1680, with rows 490px high.
    assert_places(
      &workspace,
      [
        ((100, 20), beside(&first, Left)),
        ((400, 500), beside(&first, Left)),
        ((430, 500), beside(&first, Right)),
        ((800, 980), beside(&first, Right)),
        ((415, 100), split(&first, Top)),
        ((415, 900), split(&first, Bottom)),
        ((1265, 50), beside(&top, Top)),
        ((1265, 450), beside(&top, Bottom)),
        ((1265, 600), beside(&bottom, Top)),
        ((1265, 245), beside(&second, Right)),
        ((1650, 50), beside(&second, Right)),
        ((1900, 50), beside(&second, Right)),
      ],
    );
  }

  #[test]
  fn a_workspace_without_tiles_takes_a_window_anywhere() {
    for layout in [Layout::Split, Layout::Scrolling] {
      let (workspace, _state) = workspace(layout, vec![]);
      assert_places(&workspace, [((10, 10), DropPlace::Into)]);
    }
  }
}
