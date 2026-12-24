use anyhow::Context;
use wm_common::{
  ActiveDrag, ActiveDragOperation, FullscreenStateConfig, WindowState,
};
use wm_platform::{Point, Rect, ResizeEdges};

use crate::{
  commands::{
    container::{
      flatten_child_split_containers, flatten_split_container,
      move_container_within_tree, set_focused_descendant,
    },
    window::{join_stack, update_window_state},
  },
  events::{float_for_drag, update_floating_window_position},
  layout::{
    edge_resize::drag_and_hold,
    scrolling::{column_of, ColumnHold},
    window_drop::{
      dragged_tile, stack_drop, window_drop, window_drop_on, DropPlace,
      WindowDrop,
    },
  },
  models::{
    Container, InsertionTarget, NonTilingWindow, TilingWindow,
    WindowContainer, Workspace,
  },
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// Handles the event for when a window is finished being moved or resized
/// by the user (e.g. via the window's drag handles).
///
/// This resizes the window if it's a tiling window and attach a dragged
/// floating window, which is dropped where `drop_point` is, or else where
/// the cursor is.
///
/// TODO: Move this to a better location - maybe a new `active_drag_ext`
/// mod.
pub fn handle_window_moved_or_resized_end(
  window: &WindowContainer,
  drop_point: Option<&Point>,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  crate::drop_indicator::hide_drop_indicator(state);

  let Some(active_drag) = window.active_drag() else {
    return Ok(());
  };

  // The mouse put the window where it is: it lands there at once, as do
  // the windows around it.
  state.pending_sync.suppress_animations();

  // The drag raised the window, so its stack's tab bar is put back behind
  // it wherever the stack ends up.
  if window
    .parent()
    .is_some_and(|parent| parent.as_stack().is_some())
  {
    state.pending_sync.queue_tab_bar_update();
  }

  match &window {
    WindowContainer::NonTilingWindow(window) => {
      let is_move =
        matches!(active_drag.operation, Some(ActiveDragOperation::Move));

      if is_move {
        let point = drop_point_or_cursor(drop_point, state)?;
        if drop_onto_tab_bar(window, &point, state, config)? {
          return Ok(());
        }
      }

      let is_maximized = window.native().is_maximized();

      window.update_native_properties(|properties| {
        properties.is_maximized = is_maximized;
      });

      let nearest_monitor = state
        .nearest_monitor(&window.native())
        .context("Failed to get workspace of nearest monitor.")?;

      let should_fullscreen = window.should_fullscreen(
        &nearest_monitor
          .displayed_workspace()
          .context("No workspace.")?,
      )?;

      if is_maximized || should_fullscreen {
        let fullscreen_state = if let WindowState::Fullscreen(
          fullscreen_state,
        ) = window.state()
        {
          fullscreen_state
        } else {
          config
            .value
            .window_behavior
            .state_defaults
            .fullscreen
            .clone()
        };

        let window = update_window_state(
          window.clone().into(),
          WindowState::Fullscreen(FullscreenStateConfig {
            maximized: is_maximized,
            ..fullscreen_state
          }),
          state,
          config,
        )?;

        window.set_active_drag(None);

        if is_maximized {
          // Dequeue the window from redraw if it's maximized, since the
          // window is already in the correct state.
          state
            .pending_sync
            .dequeue_container_from_redraw(window.clone());
        } else {
          // Force a redraw to snap the window to the monitor edges.
          // TODO: Skip redraw if it's already matches fullscreen frame.
          state.pending_sync.queue_container_to_redraw(window.clone());
        }

        return Ok(());
      }

      if active_drag.is_from_floating {
        match active_drag.operation {
          Some(ActiveDragOperation::Resize) => {
            crate::particles::note_resize(state, &window.clone().into());
          }
          Some(ActiveDragOperation::Move) => {
            crate::particles::note_move(state, &window.clone().into());
          }
          None => {}
        }
        update_floating_window_position(
          window,
          window.native_properties().frame,
          &nearest_monitor,
          state,
        )?;
        window.set_active_drag(None);
      } else {
        // Seed `window_target_positions` with the current drag position,
        // where the window lands from.
        state
          .window_target_positions
          .insert(window.id(), window.native_properties().frame);

        crate::particles::note_move(state, &window.clone().into());

        // Window is a temporary floating window that should be
        // reverted back to tiling.
        let point = drop_point_or_cursor(drop_point, state)?;
        let window = drop_as_tiling_window(window, &point, state, config)?;
        window.set_active_drag(None);
      }
    }
    WindowContainer::TilingWindow(window) => {
      end_tiling_drag(window, &active_drag, state)?;
    }
  }

  Ok(())
}

fn drop_point_or_cursor(
  drop_point: Option<&Point>,
  state: &WmState,
) -> anyhow::Result<Point> {
  match drop_point {
    Some(point) => Ok(point.clone()),
    None => Ok(state.dispatcher.cursor_position()?),
  }
}

/// Takes the size a tiling window was dragged to as its tiling size, by
/// the edges its border was dragged by.
fn end_tiling_drag(
  window: &TilingWindow,
  active_drag: &ActiveDrag,
  state: &mut WmState,
) -> anyhow::Result<()> {
  tracing::info!(
    "Tiling window move/resize ended: {}",
    window.as_window_container()?
  );

  if active_drag.operation == Some(ActiveDragOperation::Resize) {
    crate::particles::note_resize(state, &window.clone().into());

    let (edges, delta) = dragged_edges(
      &active_drag.initial_position,
      &window.native_properties().frame,
    );

    let mut hold = column_of(&window.as_container())
      .map(|(column, workspace)| ColumnHold::at(&column, &workspace))
      .transpose()?;

    for container in drag_and_hold(window, edges, delta, hold.as_mut())? {
      state.pending_sync.queue_container_to_redraw(container);
    }
  }

  window.set_active_drag(None);

  // Force a redraw of the window to snap it back to its original position.
  // This is necessary when:
  // - The window is the only tiling window in the workspace.
  // - The window is not past the movement threshold for transitioning to
  //   floating while being dragged.
  // - Resizing in a direction that doesn't change the window's tiling
  //   size.
  state.pending_sync.queue_container_to_redraw(window.clone());

  Ok(())
}

/// Edges a window's border was dragged by from `start` to `frame`, and
/// how far. One edge per axis: if both moved, the window's size changed by
/// the difference, taken as its far edge's.
fn dragged_edges(start: &Rect, frame: &Rect) -> (ResizeEdges, (i32, i32)) {
  let is_left = frame.left != start.left && frame.right == start.right;
  let is_top = frame.top != start.top && frame.bottom == start.bottom;

  let edges = ResizeEdges {
    left: is_left,
    right: !is_left && frame.width() != start.width(),
    top: is_top,
    bottom: !is_top && frame.height() != start.height(),
  };

  let dx = if is_left {
    frame.left - start.left
  } else {
    frame.width() - start.width()
  };
  let dy = if is_top {
    frame.top - start.top
  } else {
    frame.height() - start.height()
  };

  (edges, (dx, dy))
}

/// Handles transition from temporary floating window to tiling window on
/// drag end, with the cursor at `mouse_pos`.
fn drop_as_tiling_window(
  moved_window: &NonTilingWindow,
  mouse_pos: &Point,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  tracing::info!(
    "Tiling window drag ended: {}",
    moved_window.as_window_container()?
  );

  let drop = window_drop(moved_window, mouse_pos, state)?
    .context("Couldn't find workspace for window drop.")?;
  put_dropped_window(moved_window, &drop, state, config)
}

/// Moves tiling `window` to where dragging it with the mouse to `point`
/// on `workspace` and letting go puts it, displayed or not (see
/// `WindowDrop`). A window of a stack brings its whole stack along.
pub fn place_tiling_window(
  window: &TilingWindow,
  workspace: &Workspace,
  point: &Point,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<()> {
  float_for_drag(&window.clone().into(), false, state, config)?;

  let floating = state
    .container_by_id(window.id())
    .and_then(|container| NonTilingWindow::try_from(container).ok())
    .context("Window didn't float to be placed.")?;

  let drop = window_drop_on(workspace.clone(), point)?;
  put_dropped_window(&floating, &drop, state, config)?;
  Ok(())
}

/// Puts `moved_window`, floating while dragged, back into tiling where
/// `drop` says.
fn put_dropped_window(
  moved_window: &NonTilingWindow,
  drop: &WindowDrop,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<WindowContainer> {
  let tile = dragged_tile(moved_window);
  let workspace = &drop.workspace;

  // Still floating as it crosses to another workspace, so the layout it
  // came from isn't touched again.
  if tile.workspace().map(|ws| ws.id()) != Some(workspace.id()) {
    move_container_within_tree(
      &tile,
      &workspace.clone().into(),
      workspace.child_count(),
      state,
    )?;
  }

  let origin = InsertionTarget::previous_of(&tile);
  if let Some(request) = drop.view_request(&tile) {
    workspace.request_view(request);
  }

  let insertion_target = drop.make_room(&tile, &config.value.gaps)?;
  match &tile {
    Container::Stack(stack) => {
      stack.set_insertion_target(insertion_target);
    }
    _ => moved_window.set_insertion_target(insertion_target),
  }

  let tiled_window = update_window_state(
    moved_window.clone().into(),
    WindowState::Tiling,
    state,
    config,
  )?;

  if !matches!(drop.place, DropPlace::Back) {
    flatten_left_split(origin.as_ref())?;

    // Splitting the only tile leaves the split the only child.
    flatten_child_split_containers(&workspace.clone().into())?;
  }

  state
    .pending_sync
    .queue_containers_to_redraw(workspace.tiling_children());

  Ok(tiled_window)
}

/// Flattens the split at `origin`, which a tile was dragged out of, if it
/// has a single tile left. That tile would have new windows open along the
/// split otherwise.
fn flatten_left_split(
  origin: Option<&InsertionTarget>,
) -> anyhow::Result<()> {
  let left_split = origin
    .and_then(|origin| origin.target_parent.as_split())
    .filter(|split| {
      !split.is_detached()
        && split.child_count() == 1
        && !split.children()[0].is_split()
    });

  match left_split {
    Some(split) => flatten_split_container(split.clone()),
    None => Ok(()),
  }
}

/// Moves a dragged window into the stack whose tab bar it was dropped on.
/// A window of a stack brings its whole stack along.
///
/// Returns whether the window was dropped onto a tab bar.
fn drop_onto_tab_bar(
  window: &NonTilingWindow,
  cursor: &Point,
  state: &mut WmState,
  config: &UserConfig,
) -> anyhow::Result<bool> {
  let Some(target) = stack_drop(window, cursor, state) else {
    return Ok(false);
  };

  tracing::info!(
    "Window dropped onto a tab bar: {}",
    window.as_window_container()?
  );

  let tile = dragged_tile(window);
  let origin = InsertionTarget::previous_of(&tile);
  let moved = match &tile {
    Container::Stack(stack) => stack.windows(),
    _ => vec![window.clone().into()],
  };

  // Kept in their order, wherever they go among the tabs.
  let first_index =
    target.new_tab_index(config.value.stack.new_tab_position);

  for (offset, moved_window) in moved.into_iter().enumerate() {
    let is_dragged = moved_window.id() == window.id();
    moved_window.set_active_drag(None);

    let joined = join_stack(
      moved_window,
      &target,
      first_index + offset,
      state,
      config,
    )?;

    // A window taken in like this is never auto-stacked elsewhere.
    state.auto_stack.mark_settled(joined.native().id());

    if is_dragged {
      set_focused_descendant(&joined.into(), None);
    }
  }
  flatten_left_split(origin.as_ref())?;

  state
    .pending_sync
    .queue_containers_to_redraw(target.windows())
    .queue_focus_change();

  Ok(true)
}

#[cfg(test)]
mod tests {
  use std::mem::ManuallyDrop;

  use wm_common::{
    ActiveDrag, ActiveDragOperation, FloatingStateConfig, Layout,
    WindowState,
  };
  use wm_platform::{LengthValue, Point, Rect, RectDelta};

  use super::{
    drop_as_tiling_window, handle_window_moved_or_resized_end,
    place_tiling_window,
  };
  use crate::{
    commands::{
      container::{attach_container, set_focused_descendant},
      window::{set_window_size, update_window_state},
    },
    events::handle_window_moved_or_resized::update_drag_state,
    layout::{
      is_hidden_in_layout,
      scrolling::sync_view,
      window_drop::{dragged_tile, window_drop},
    },
    models::{
      tile_of, Monitor, NonTilingWindow, SplitContainer, StackContainer,
      TilingContainer, TilingWindow, WindowContainer, Workspace,
    },
    test_utils::{
      child_ids, is_near, mock_bounds,
      mock_gapped_column as vertical_split, mock_gapped_config as config,
      mock_gapped_window as window, mock_inner_gaps, mock_working_area,
      MOCK_MONITOR_WIDTH,
    },
    traits::{
      CommonGetters, PositionGetters, TilingSizeGetters, WindowGetters,
    },
    user_config::UserConfig,
    wm_state::WmState,
  };

  /// A scrolling workspace of `columns`, each half the 1680px width.
  fn scrolling(columns: Vec<TilingContainer>) -> Workspace {
    Workspace::mock()
      .layout(Layout::Scrolling)
      .gaps_config(mock_inner_gaps())
      .tiling_containers(columns)
      .call()
  }

  /// Stack of `tabs` with the windows' gaps.
  fn stack(tabs: Vec<TilingContainer>) -> StackContainer {
    let stack = StackContainer::mock().tiling_containers(tabs).call();
    stack.set_gaps_config(mock_inner_gaps());
    stack
  }

  /// Never dropped, which would restore its mock windows via Win32 calls.
  fn state(monitors: Vec<Monitor>) -> ManuallyDrop<WmState> {
    ManuallyDrop::new(WmState::mock(monitors))
  }

  /// A monitor displaying `workspace`, `x` pixels right of the origin.
  fn monitor(workspace: &Workspace, x: i32) -> Monitor {
    let offset =
      |rect: Rect| rect.translate_to_coordinates(rect.x() + x, rect.y());

    Monitor::mock()
      .bounds(offset(mock_bounds()))
      .working_area(offset(mock_working_area()))
      .workspaces(vec![workspace.clone()])
      .call()
  }

  /// Drags `window` far enough to float it, as an interactive move does.
  fn start_drag(
    window: &TilingWindow,
    state: &mut WmState,
    config: &UserConfig,
  ) -> NonTilingWindow {
    let frame = window.to_rect().unwrap();
    window.set_active_drag(Some(ActiveDrag {
      operation: None,
      is_from_floating: false,
      initial_position: frame.clone(),
    }));

    let moved = frame.translate_to_coordinates(frame.x() + 50, frame.y());
    update_drag_state(&window.clone().into(), &moved, state, config)
      .unwrap();

    let floating = state
      .container_by_id(window.id())
      .and_then(|container| NonTilingWindow::try_from(container).ok())
      .unwrap();
    sync_views(state);
    floating
  }

  /// Scrolls the scrolling workspaces as every sync does.
  fn sync_views(state: &WmState) {
    for workspace in state.workspaces() {
      if workspace.layout() == Layout::Scrolling {
        sync_view(&workspace).unwrap();
      }
    }
  }

  /// Drops `window`, dragged by its center, at `(x, y)`, where it has to
  /// land as the drop indicator shows.
  fn drop_at(
    window: &NonTilingWindow,
    x: i32,
    y: i32,
    state: &mut WmState,
    config: &UserConfig,
  ) -> WindowContainer {
    let point = Point { x, y };
    window.update_native_properties(|properties| {
      let (width, height) =
        (properties.frame.width(), properties.frame.height());
      properties.frame =
        Rect::from_xy(x - width / 2, y - height / 2, width, height);
    });

    let shown = window_drop(window, &point, state)
      .unwrap()
      .unwrap()
      .landing_rect(&dragged_tile(window))
      .unwrap();

    let dropped =
      drop_as_tiling_window(window, &point, state, config).unwrap();
    dropped.set_active_drag(None);
    sync_views(state);

    let rect = tile(&dropped).to_rect().unwrap();
    assert!(
      is_near(&rect, &shown),
      "({x}, {y}): {shown:?} shown, {rect:?} landed"
    );

    dropped
  }

  /// `window` as it is in the tree now.
  fn tiling_window(
    window: &TilingWindow,
    state: &WmState,
  ) -> TilingWindow {
    state
      .container_by_id(window.id())
      .and_then(|container| container.as_tiling_window().cloned())
      .unwrap()
  }

  fn rects(windows: &[TilingWindow], state: &WmState) -> Vec<Rect> {
    windows
      .iter()
      .map(|window| tiling_window(window, state).to_rect().unwrap())
      .collect()
  }

  fn assert_size(container: &impl TilingSizeGetters, size: f32) {
    let actual = container.tiling_size();
    assert!((actual - size).abs() < 1e-3, "{actual} != {size}");
  }

  fn tile(window: &WindowContainer) -> TilingContainer {
    tile_of(window.as_container().as_tiling_window().unwrap())
  }

  #[test]
  fn ending_a_drag_on_a_column_keeps_its_width() {
    let (first, second, third) = (window(), window(), window());
    let workspace =
      scrolling(vec![first.clone().into(), second.into(), third.into()]);
    let mut state = state(vec![monitor(&workspace, 0)]);

    // A click on the title bar ends a drag with the window's own frame.
    for _ in 0..3 {
      let width = first.to_rect().unwrap().width();
      set_window_size(
        first.clone().into(),
        Some(LengthValue::from_px(width)),
        None,
        &mut state,
      )
      .unwrap();
    }

    assert_size(&first, 0.5);
    assert_eq!(first.to_rect().unwrap().width(), 830);

    set_window_size(
      first.clone().into(),
      Some(LengthValue::from_px(1680)),
      None,
      &mut state,
    )
    .unwrap();
    assert_size(&first, 1.);
  }

  #[test]
  fn a_column_dragged_to_the_strip_end_keeps_its_width() {
    let (first, moved, last) = (window(), window(), window());
    let workspace = scrolling(vec![
      first.clone().into(),
      moved.clone().into(),
      last.clone().into(),
    ]);
    first.set_tiling_size(0.3);
    moved.set_tiling_size(0.3);
    last.set_tiling_size(0.3);
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&moved.clone().into(), None);

    let floating = start_drag(&moved, &mut state, &config);
    assert_size(&first, 0.3);
    assert_size(&last, 0.3);

    // Past the strip's end, which the remaining columns leave at about
    // 60% of the workspace width.
    let dropped = drop_at(&floating, 1300, 500, &mut state, &config);

    assert_eq!(dropped.state(), WindowState::Tiling);
    assert_eq!(
      child_ids(&workspace),
      vec![first.id(), last.id(), moved.id()]
    );
    assert_size(&first, 0.3);
    assert_size(&last, 0.3);
    assert_size(&tile(&dropped), 0.3);
  }

  #[test]
  fn a_row_dragged_onto_another_column_joins_it() {
    let (left, top, bottom) = (window(), window(), window());
    let column =
      vertical_split(vec![top.clone().into(), bottom.clone().into()]);
    let workspace =
      scrolling(vec![left.clone().into(), column.clone().into()]);
    left.set_tiling_size(0.4);
    column.set_tiling_size(0.7);
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&top.clone().into(), None);

    let floating = start_drag(&top, &mut state, &config);
    assert!(!column.is_detached(), "kept for it to go back to");

    // Low in the middle of the left column.
    let dropped = drop_at(&floating, 330, 900, &mut state, &config);

    // The column left with a single row is that row again.
    assert!(column.is_detached());
    assert_size(&bottom, 0.7);

    let new_column = left.parent().unwrap();
    assert_eq!(new_column.parent().unwrap().id(), workspace.id());
    assert_eq!(child_ids(&new_column), vec![left.id(), dropped.id()]);
    assert_size(&new_column.as_tiling_container().unwrap(), 0.4);
    assert_eq!(child_ids(&workspace), vec![new_column.id(), bottom.id()]);
    assert_size(&bottom, 0.7);
  }

  #[test]
  fn a_window_dropped_on_a_column_becomes_one_of_its_own() {
    // Its left and right side, and the middle, where a row would go below
    // or above others only near the top or bottom.
    for (x, index) in [(100, 0), (380, 0), (450, 1), (750, 1)] {
      let windows = [window(), window(), window()];
      let workspace =
        scrolling(windows.iter().map(|w| w.clone().into()).collect());
      let (mut state, config) =
        (state(vec![monitor(&workspace, 0)]), config());
      set_focused_descendant(&windows[2].clone().into(), None);
      set_focused_descendant(&windows[0].clone().into(), None);
      sync_views(&state);

      let floating = start_drag(&windows[2], &mut state, &config);
      let dropped = drop_at(&floating, x, 500, &mut state, &config);

      assert_eq!(workspace.child_count(), 3);
      assert_eq!(dropped.index(), index, "at {x}");
      assert_size(&tile(&dropped), 0.5);
    }
  }

  #[test]
  fn dropping_a_stacked_row_leaves_no_single_row_column() {
    let (left, tab, other_tab, bottom) =
      (window(), window(), window(), window());
    let stack = stack(vec![tab.clone().into(), other_tab.into()]);
    let column = vertical_split(vec![stack.into(), bottom.clone().into()]);
    let workspace = scrolling(vec![left.into(), column.clone().into()]);
    column.set_tiling_size(0.7);
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&tab.clone().into(), None);

    let floating = start_drag(&tab, &mut state, &config);
    let dropped = drop_at(&floating, 20, 500, &mut state, &config);

    assert_eq!(tile(&dropped).index(), 0);
    assert!(column.is_detached());
    assert_eq!(bottom.parent().unwrap().id(), workspace.id());
    assert_size(&bottom, 0.7);
  }

  #[test]
  fn dragging_the_focused_column_keeps_the_strip_in_place() {
    let windows = [window(), window(), window(), window()];
    let workspace =
      scrolling(windows.iter().map(|w| w.clone().into()).collect());
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());

    set_focused_descendant(&windows[0].clone().into(), None);
    set_focused_descendant(&windows[3].clone().into(), None);
    sync_view(&workspace).unwrap();
    assert_eq!(workspace.scroll_offset(), 1700);

    start_drag(&windows[3], &mut state, &config);
    sync_view(&workspace).unwrap();

    // The column now in its place, left of the gap, stays where it was.
    assert_eq!(workspace.scroll_offset(), 1700);
    assert!(!is_hidden_in_layout(&windows[2]));
  }

  #[test]
  fn a_column_resized_by_its_left_edge_keeps_its_right_edge() {
    let (first, second, third) = (window(), window(), window());
    let workspace = scrolling(vec![
      first.clone().into(),
      second.clone().into(),
      third.clone().into(),
    ]);
    for column in [&first, &second, &third] {
      column.set_tiling_size(0.3);
    }
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());

    set_focused_descendant(&second.clone().into(), None);
    sync_view(&workspace).unwrap();

    // The window's left edge dragged 200px further left, which leaves
    // room on screen right of it.
    let initial = second.to_rect().unwrap();
    let resized = Rect::from_ltrb(
      initial.left - 200,
      initial.top,
      initial.right,
      initial.bottom,
    );
    second.set_active_drag(Some(ActiveDrag {
      operation: Some(ActiveDragOperation::Resize),
      is_from_floating: false,
      initial_position: initial.clone(),
    }));
    second.update_native_properties(|properties| {
      properties.frame = resized.clone();
    });

    handle_window_moved_or_resized_end(
      &second.clone().into(),
      None,
      &mut state,
      &config,
    )
    .unwrap();
    sync_view(&workspace).unwrap();

    let rect = second.to_rect().unwrap();
    assert_eq!(rect.right, initial.right);
    assert!((rect.left - resized.left).abs() <= 1, "{rect:?}");

    // Dragged there by the mouse, it lands there at once.
    assert!(state.pending_sync.animations_suppressed());
  }

  #[test]
  fn a_split_window_resized_by_its_border_only_moves_that_edge() {
    let (left, middle, right) = (window(), window(), window());
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![
        left.clone().into(),
        middle.clone().into(),
        right.clone().into(),
      ])
      .call();
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    let (left_rect, initial) =
      (left.to_rect().unwrap(), middle.to_rect().unwrap());

    // Its right border dragged 120px right.
    middle.set_active_drag(Some(ActiveDrag {
      operation: Some(ActiveDragOperation::Resize),
      is_from_floating: false,
      initial_position: initial.clone(),
    }));
    middle.update_native_properties(|properties| {
      properties.frame = Rect::from_ltrb(
        initial.left,
        initial.top,
        initial.right + 120,
        initial.bottom,
      );
    });

    handle_window_moved_or_resized_end(
      &middle.clone().into(),
      None,
      &mut state,
      &config,
    )
    .unwrap();

    let rect = middle.to_rect().unwrap();
    assert_eq!(left.to_rect().unwrap(), left_rect);
    assert_eq!(rect.left, initial.left);
    assert!((rect.right - (initial.right + 120)).abs() <= 1, "{rect:?}");
    assert!(middle.active_drag().is_none());
  }

  #[test]
  fn a_window_partly_past_a_scrolling_workspace_stays_shown() {
    let workspace = scrolling(vec![window().into()]);
    let _state = state(vec![monitor(&workspace, 0)]);

    for window_state in [
      WindowState::Floating(FloatingStateConfig::default()),
      WindowState::Fullscreen(
        config().value.window_behavior.state_defaults.fullscreen,
      ),
    ] {
      let window = NonTilingWindow::mock()
        .state(window_state)
        .floating_placement(Rect::from_xy(-100, 100, 400, 300))
        .call();
      attach_container(
        &window.clone().into(),
        &workspace.clone().into(),
        None,
      )
      .unwrap();

      assert!(!is_hidden_in_layout(&window));
    }
  }

  #[test]
  fn a_floated_column_tiles_back_at_its_width() {
    let (first, moved, last) = (window(), window(), window());
    let workspace =
      scrolling(vec![first.into(), moved.clone().into(), last.into()]);
    moved.set_tiling_size(0.7);
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    let floating = WindowState::Floating(FloatingStateConfig::default());

    let moved =
      update_window_state(moved.into(), floating, &mut state, &config)
        .unwrap();
    attach_container(&window().into(), &workspace.clone().into(), None)
      .unwrap();

    let moved =
      update_window_state(moved, WindowState::Tiling, &mut state, &config)
        .unwrap();

    assert_eq!(moved.index(), 1);
    assert_size(&tile(&moved), 0.7);
  }

  #[test]
  fn a_window_moves_between_split_and_scrolling_workspaces() {
    let (split_left, split_right) = (window(), window());
    let split = Workspace::mock()
      .name("2".into())
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![
        split_left.clone().into(),
        split_right.clone().into(),
      ])
      .call();
    let column = window();
    let workspace = scrolling(vec![column.clone().into()]);
    column.set_tiling_size(0.6);
    let (mut state, config) = (
      state(vec![
        monitor(&workspace, 0),
        monitor(&split, MOCK_MONITOR_WIDTH),
      ]),
      config(),
    );

    // Into the scrolling workspace, as a new column past the strip's end.
    set_focused_descendant(&split_left.clone().into(), None);
    let floating = start_drag(&split_left, &mut state, &config);
    let dropped = drop_at(&floating, 1600, 500, &mut state, &config);

    assert_eq!(child_ids(&workspace), vec![column.id(), dropped.id()]);
    assert_size(&tile(&dropped), 0.5);
    assert_size(&column, 0.6);
    assert_size(&split_right, 1.);

    // And back out, right of the other window.
    let dropped = dropped.as_container().as_tiling_window().cloned();
    let floating = start_drag(&dropped.unwrap(), &mut state, &config);
    let dropped = drop_at(
      &floating,
      MOCK_MONITOR_WIDTH + 1600,
      500,
      &mut state,
      &config,
    );

    assert_eq!(child_ids(&split), vec![split_right.id(), dropped.id()]);
    assert_size(&split_right, 0.5);
    assert_eq!(child_ids(&workspace), vec![column.id()]);
    assert_size(&column, 0.6);
  }

  /// Windows side by side on a workspace that splits, or below each other
  /// in its only child.
  fn split_workspace(
    windows: &[TilingWindow],
    is_nested: bool,
  ) -> Workspace {
    let tiles = windows.iter().map(|w| w.clone().into()).collect();
    Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(if is_nested {
        vec![vertical_split(tiles).into()]
      } else {
        tiles
      })
      .call()
  }

  #[test]
  fn a_window_dragged_past_its_neighbour_lands_right_beside_it() {
    let config = config();

    // On the right side of the second window, then the left side of the
    // third, the first being dragged off: 0..830 and 850..1680.
    for x in [700, 900] {
      let windows = [window(), window(), window()];
      let workspace = split_workspace(&windows, false);
      windows[0].set_tiling_size(0.2);
      windows[1].set_tiling_size(0.4);
      windows[2].set_tiling_size(0.4);
      let mut state = state(vec![monitor(&workspace, 0)]);
      set_focused_descendant(&windows[0].clone().into(), None);

      let floating = start_drag(&windows[0], &mut state, &config);
      let dropped = drop_at(&floating, x, 500, &mut state, &config);

      assert_eq!(
        child_ids(&workspace),
        vec![windows[1].id(), dropped.id(), windows[2].id()]
      );
      assert_size(&tile(&dropped), 0.2);
      assert_size(&windows[1], 0.4);
      assert_size(&windows[2], 0.4);
    }
  }

  #[test]
  fn a_window_dropped_in_the_middle_of_another_shares_its_slot() {
    let windows = [window(), window(), window()];
    let workspace = split_workspace(&windows, true);
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&windows[0].clone().into(), None);

    let floating = start_drag(&windows[0], &mut state, &config);
    state.pending_sync.clear();
    let dropped = drop_at(&floating, 1200, 245, &mut state, &config);

    let row = windows[1].parent().unwrap();
    assert_eq!(child_ids(&row), vec![windows[1].id(), dropped.id()]);
    assert_eq!(child_ids(&workspace), vec![row.id(), windows[2].id()]);

    let redrawn = state.windows_to_redraw();
    for window in &windows {
      assert!(redrawn.iter().any(|other| other.id() == window.id()));
    }
  }

  #[test]
  fn a_window_dropped_on_another_monitor_leaves_its_own_layout_alone() {
    let windows = [window(), window(), window()];
    let workspace = split_workspace(&windows, true);
    let other = window();
    let other_workspace =
      split_workspace(std::slice::from_ref(&other), false);
    let (mut state, config) = (
      state(vec![
        monitor(&workspace, 0),
        monitor(&other_workspace, MOCK_MONITOR_WIDTH),
      ]),
      config(),
    );
    set_focused_descendant(&windows[0].clone().into(), None);

    let floating = start_drag(&windows[0], &mut state, &config);
    let dropped = drop_at(
      &floating,
      MOCK_MONITOR_WIDTH + 100,
      500,
      &mut state,
      &config,
    );

    assert_eq!(
      child_ids(&other_workspace),
      vec![dropped.id(), other.id()]
    );
    assert_size(&other, 0.5);
    assert_size(&windows[1], 0.5);
    assert_size(&windows[2], 0.5);
  }

  #[test]
  fn placing_a_window_puts_it_where_dropping_it_there_would() {
    let (moved, left, right) = (window(), window(), window());
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![
        moved.clone().into(),
        left.clone().into(),
        right.clone().into(),
      ])
      .call();
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&moved.clone().into(), None);

    // Near the right edge of the right window.
    let rect = right.to_rect().unwrap();
    let point = Point {
      x: rect.right - 10,
      y: rect.center_point().y,
    };
    place_tiling_window(&moved, &workspace, &point, &mut state, &config)
      .unwrap();

    assert_eq!(
      child_ids(&workspace),
      vec![left.id(), right.id(), moved.id()]
    );
    let placed = state.container_by_id(moved.id()).unwrap();
    assert!(placed.as_tiling_window().is_some(), "tiling again");
  }

  #[test]
  fn a_window_dropped_along_an_edge_goes_beside_all_there() {
    let windows = [window(), window(), window(), window()];
    let [left, top, bottom, moved] = &windows;
    let right =
      vertical_split(vec![top.clone().into(), bottom.clone().into()]);
    let workspace = Workspace::mock()
      .gaps_config(mock_inner_gaps())
      .tiling_containers(vec![
        left.clone().into(),
        right.clone().into(),
        moved.clone().into(),
      ])
      .call();
    let (mut state, config) =
      (state(vec![monitor(&workspace, 0)]), config());
    set_focused_descendant(&moved.clone().into(), None);

    // Along the right edge that the two on the right share.
    let floating = start_drag(moved, &mut state, &config);
    let dropped = drop_at(&floating, 1670, 700, &mut state, &config);
    assert_eq!(
      child_ids(&workspace),
      vec![left.id(), right.id(), moved.id()]
    );

    // Along the bottom edge, all the way across.
    let dropped = dropped.as_container().as_tiling_window().cloned();
    let floating = start_drag(&dropped.unwrap(), &mut state, &config);
    let dropped = drop_at(&floating, 400, 995, &mut state, &config);

    let others = left.parent().unwrap();
    assert_eq!(child_ids(&others), vec![left.id(), right.id()]);
    assert_eq!(child_ids(&workspace), vec![others.id(), moved.id()]);
    assert_eq!(
      dropped.to_rect().unwrap(),
      Rect::from_xy(0, 510, 1680, 490)
    );
  }

  #[test]
  fn a_tile_dropped_where_it_was_picked_up_goes_back_there() {
    for is_scrolling in [false, true] {
      let windows = [window(), window(), window(), window()];
      let [left, top, bottom, right] = &windows;
      let column =
        vertical_split(vec![top.clone().into(), bottom.clone().into()]);
      let tiles = vec![
        left.clone().into(),
        column.clone().into(),
        right.clone().into(),
      ];
      let workspace = if is_scrolling {
        scrolling(tiles)
      } else {
        Workspace::mock()
          .gaps_config(mock_inner_gaps())
          .tiling_containers(tiles)
          .call()
      };
      left.set_tiling_size(0.5);
      column.set_tiling_size(0.3);
      right.set_tiling_size(0.2);
      top.set_tiling_size(0.3);
      bottom.set_tiling_size(0.7);
      let (mut state, config) =
        (state(vec![monitor(&workspace, 0)]), config());
      sync_views(&state);

      for window in &windows {
        let window = tiling_window(window, &state);
        set_focused_descendant(&window.clone().into(), None);
        sync_views(&state);
        let before = rects(&windows, &state);
        let center = window.to_rect().unwrap().center_point();

        let floating = start_drag(&window, &mut state, &config);
        drop_at(
          &floating,
          center.x + 20,
          center.y - 20,
          &mut state,
          &config,
        );

        assert_eq!(rects(&windows, &state), before);
      }
      assert_eq!(
        child_ids(&workspace),
        vec![left.id(), column.id(), right.id()]
      );
    }
  }

  /// A workspace of `windows` to drag about: side by side, in nested
  /// splits, with a stack, one alone in a split, or in columns.
  fn varied_workspace(kind: usize, windows: &[TilingWindow]) -> Workspace {
    let tile = |index: usize| -> TilingContainer {
      let window = windows[index].clone();
      #[allow(clippy::cast_precision_loss)]
      window.set_tiling_size((index + 1) as f32 / 10.);
      window.into()
    };
    let row = |tiles| {
      SplitContainer::mock()
        .gaps_config(mock_inner_gaps())
        .tiling_containers(tiles)
        .call()
    };

    let (layout, tiles) = match kind {
      0 => (Layout::Split, (0..4).map(tile).collect()),
      1 => (
        Layout::Split,
        vec![
          tile(0),
          vertical_split(vec![
            tile(1),
            row(vec![tile(2), tile(3)]).into(),
          ])
          .into(),
        ],
      ),
      2 => (
        Layout::Split,
        vec![
          vertical_split(vec![tile(0)]).into(),
          vertical_split(vec![
            stack(vec![tile(1), tile(2)]).into(),
            tile(3),
          ])
          .into(),
        ],
      ),
      3 => (Layout::Scrolling, (0..4).map(tile).collect()),
      _ => (
        Layout::Scrolling,
        vec![
          vertical_split(vec![tile(0), tile(1)]).into(),
          stack(vec![tile(2), tile(3)]).into(),
        ],
      ),
    };

    let mut gaps = mock_inner_gaps();
    gaps.outer_gap = RectDelta::new(
      LengthValue::from_px(10),
      LengthValue::from_px(10),
      LengthValue::from_px(10),
      LengthValue::from_px(10),
    );
    gaps.single_window_outer_gap = Some(RectDelta::new(
      LengthValue::from_px(50),
      LengthValue::from_px(50),
      LengthValue::from_px(50),
      LengthValue::from_px(50),
    ));

    Workspace::mock()
      .layout(layout)
      .gaps_config(gaps)
      .tiling_containers(tiles)
      .call()
  }

  /// `drop_at` checks each.
  #[test]
  fn tiles_land_where_the_indicator_shows() {
    let config = config();

    for kind in 0..5 {
      for moved in 0..4 {
        for x in (-30..1720).step_by(97) {
          for y in (-30..1040).step_by(105) {
            let windows = [window(), window(), window(), window()];
            let workspace = varied_workspace(kind, &windows);
            let mut state = state(vec![monitor(&workspace, 0)]);
            set_focused_descendant(&windows[moved].clone().into(), None);
            sync_views(&state);

            let floating =
              start_drag(&windows[moved], &mut state, &config);
            drop_at(&floating, x, y, &mut state, &config);
          }
        }
      }
    }
  }
}
