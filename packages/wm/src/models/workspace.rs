use std::{
  cell::{Ref, RefCell, RefMut},
  collections::VecDeque,
  rc::Rc,
};

use anyhow::Context;
use uuid::Uuid;
use wm_common::{
  ContainerDto, GapsConfig, Layout, ScrollingLayoutConfig, StrutsConfig,
  TilingDirection, WorkspaceConfig, WorkspaceDto,
};
use wm_platform::{Rect, RectDelta};

use crate::{
  impl_common_getters, impl_container_debug,
  layout::scrolling::{StripView, ViewRequest},
  models::{
    Container, DirectionContainer, TilingContainer, WindowContainer,
  },
  traits::{
    inner_gaps_px, CommonGetters, PositionGetters, TilingDirectionGetters,
  },
};

#[derive(Clone)]
pub struct Workspace(Rc<RefCell<WorkspaceInner>>);

#[derive(Debug)]
struct WorkspaceInner {
  id: Uuid,
  parent: Option<Container>,
  children: VecDeque<Container>,
  child_focus_order: VecDeque<Uuid>,
  config: WorkspaceConfig,
  gaps_config: GapsConfig,
  /// See `WindowEffectsConfig::border_inset`.
  border_inset: i32,
  tiling_direction: TilingDirection,
  layout: Layout,
  scrolling_config: ScrollingLayoutConfig,
  /// Where a scrolling layout's view is.
  strip_view: StripView,
  /// Whether this is the special workspace, which is kept out of
  /// workspace cycling.
  is_special: bool,
}

impl Workspace {
  pub fn new(
    config: WorkspaceConfig,
    gaps_config: GapsConfig,
    tiling_direction: TilingDirection,
    layout: Layout,
    scrolling_config: ScrollingLayoutConfig,
    is_special: bool,
  ) -> Self {
    let workspace = WorkspaceInner {
      id: Uuid::new_v4(),
      parent: None,
      children: VecDeque::new(),
      child_focus_order: VecDeque::new(),
      config,
      gaps_config,
      border_inset: 0,
      tiling_direction,
      layout,
      scrolling_config,
      strip_view: StripView::default(),
      is_special,
    };

    Self(Rc::new(RefCell::new(workspace)))
  }

  /// Underlying config for the workspace.
  pub fn config(&self) -> WorkspaceConfig {
    self.0.borrow().config.clone()
  }

  /// Update the underlying config for the workspace.
  pub fn set_config(&self, config: WorkspaceConfig) {
    self.0.borrow_mut().config = config;
  }

  pub fn is_special(&self) -> bool {
    self.0.borrow().is_special
  }

  pub fn layout(&self) -> Layout {
    self.0.borrow().layout
  }

  pub fn set_layout(&self, layout: Layout) {
    let mut inner = self.0.borrow_mut();
    inner.layout = layout;
    inner.strip_view = StripView::default();
  }

  pub fn set_scrolling_config(
    &self,
    scrolling_config: ScrollingLayoutConfig,
  ) {
    self.0.borrow_mut().scrolling_config = scrolling_config;
  }

  pub fn scrolling_config(&self) -> ScrollingLayoutConfig {
    self.0.borrow().scrolling_config.clone()
  }

  /// The scrolling layout's struts, without cloning the rest of its
  /// config, for the strip's geometry that every column's rect reads.
  pub fn scrolling_struts(&self) -> StrutsConfig {
    self.0.borrow().scrolling_config.struts.clone()
  }

  /// How far a scrolling layout's strip is scrolled: its first column
  /// starts this far left of the left edge of the area between the
  /// struts (see `scrolling::view_rect`).
  pub fn scroll_offset(&self) -> i32 {
    self.0.borrow().strip_view.offset
  }

  pub fn strip_view(&self) -> StripView {
    self.0.borrow().strip_view.clone()
  }

  pub fn set_strip_view(&self, strip_view: StripView) {
    self.0.borrow_mut().strip_view = strip_view;
  }

  /// Asks the next sync of a scrolling layout's view for `request`.
  pub fn request_view(&self, request: ViewRequest) {
    self.0.borrow_mut().strip_view.request(request);
  }

  /// Runs `update` on the scrolling layout's view state.
  pub fn update_strip_view<R>(
    &self,
    update: impl FnOnce(&mut StripView) -> R,
  ) -> R {
    update(&mut self.0.borrow_mut().strip_view)
  }

  /// Whether the workspace is currently displayed by the parent monitor.
  pub fn is_displayed(&self) -> bool {
    self
      .monitor()
      .and_then(|monitor| monitor.displayed_workspace())
      .is_some_and(|workspace| workspace.id() == self.id())
  }

  pub fn set_gaps_config(&self, gaps_config: GapsConfig) {
    self.0.borrow_mut().gaps_config = gaps_config;
  }

  /// How far tiling windows are inset from their layout rect to make room
  /// for their border.
  pub fn border_inset(&self) -> i32 {
    self.0.borrow().border_inset
  }

  pub fn set_border_inset(&self, border_inset: i32) {
    self.0.borrow_mut().border_inset = border_inset;
  }

  /// Its tiles: tiling windows, and tiling stacks as one each.
  pub fn tiles(&self) -> impl Iterator<Item = TilingContainer> {
    self
      .descendants()
      .filter_map(|container| container.as_tiling_container().ok())
      .filter(|container| match container {
        TilingContainer::Split(_) => false,
        TilingContainer::Stack(_) => true,
        TilingContainer::TilingWindow(window) => window
          .parent()
          .is_none_or(|parent| parent.as_stack().is_none()),
      })
  }

  /// `outer_gap` and `single_window_outer_gap` of `gaps_config` on the
  /// monitor the workspace is on.
  fn outer_gaps_on_monitor<'a>(
    &self,
    gaps_config: &'a GapsConfig,
  ) -> (&'a RectDelta, Option<&'a RectDelta>) {
    let monitor = self.monitor();

    gaps_config.outer_gaps_on(|selector| {
      monitor
        .as_ref()
        .is_some_and(|monitor| monitor.matches(selector))
    })
  }

  /// Effective outer gaps for this workspace.
  ///
  /// Uses `single_window_outer_gap` when the workspace has a single tile,
  /// otherwise falls back to `outer_gap`.
  pub fn outer_gaps(&self) -> RectDelta {
    let gaps_config = &self.0.borrow().gaps_config;
    let (outer_gap, single_gap) = self.outer_gaps_on_monitor(gaps_config);

    // TODO: Should this be scaled by the monitor's DPI?
    match single_gap {
      Some(gap) if self.tiles().nth(1).is_none() => gap.clone(),
      _ => outer_gap.clone(),
    }
  }

  /// The rect it has while it has more than one tile.
  pub fn multi_window_rect(&self) -> anyhow::Result<Rect> {
    let gaps_config = &self.0.borrow().gaps_config;
    let (outer_gap, _) = self.outer_gaps_on_monitor(gaps_config);

    self.workspace_rect_with_gap_config(outer_gap)
  }

  /// Horizontal and vertical gaps between its tiles, in pixels.
  pub fn inner_gaps(&self) -> anyhow::Result<(i32, i32)> {
    let monitor =
      self.monitor().context("Workspace has no parent monitor.")?;

    Ok(inner_gaps_px(&self.0.borrow().gaps_config, &monitor))
  }

  /// Factor pixel gaps are scaled by on the workspace's monitor: its DPI
  /// scale with `gaps.scale_with_dpi`, else 1.
  pub fn gaps_scale_factor(&self) -> anyhow::Result<f32> {
    let monitor =
      self.monitor().context("Workspace has no parent monitor.")?;

    Ok(if self.0.borrow().gaps_config.scale_with_dpi {
      monitor.native_properties().scale_factor
    } else {
      1.
    })
  }

  /// Gets the bounds of a workspace with the given outer gap config.
  fn workspace_rect_with_gap_config(
    &self,
    outer_gaps: &RectDelta,
  ) -> anyhow::Result<Rect> {
    let monitor =
      self.monitor().context("Workspace has no parent monitor.")?;
    let scale_factor = self.gaps_scale_factor()?;

    // Get the delta between the monitor's bounds and its working area.
    let monitor_bounds = monitor.native_properties().bounds;
    let working_area_delta = monitor.working_area().delta(&monitor_bounds);

    Ok(
      monitor_bounds
        // Scale the gaps if `scale_with_dpi` is enabled. Outer gap config
        // values can be a percentage (relative to the monitor bounds), so
        // the outer gap delta needs to be applied prior to the working
        // area delta.
        .apply_delta(&outer_gaps.inverse(), Some(scale_factor))
        .apply_delta(&working_area_delta, None),
    )
  }

  /// Gets the maximum bounds of a workspace considering both `outer_gap`
  /// and `single_window_outer_gap` config values.
  pub fn max_workspace_rect(&self) -> anyhow::Result<Rect> {
    let gaps_config = &self.0.borrow().gaps_config;
    let (_, single_gap) = self.outer_gaps_on_monitor(gaps_config);
    let multi_window_rect = self.multi_window_rect()?;

    let Some(single_gap) = single_gap else {
      return Ok(multi_window_rect);
    };

    // Get the workspace rect using `single_window_outer_gap`.
    let single_window_rect =
      self.workspace_rect_with_gap_config(single_gap)?;

    Ok(multi_window_rect.union(&single_window_rect))
  }

  pub fn to_dto(&self) -> anyhow::Result<ContainerDto> {
    let rect = self.to_rect()?;
    let config = self.config();

    let children = self
      .children()
      .iter()
      .map(CommonGetters::to_dto)
      .try_collect()?;

    Ok(ContainerDto::Workspace(WorkspaceDto {
      id: self.id(),
      name: config.name,
      display_name: config.display_name,
      parent_id: self.parent().map(|parent| parent.id()),
      children,
      child_focus_order: self.0.borrow().child_focus_order.clone().into(),
      has_focus: self.has_focus(None),
      is_displayed: self.is_displayed(),
      is_special: self.is_special(),
      width: rect.width(),
      height: rect.height(),
      x: rect.x(),
      y: rect.y(),
      tiling_direction: self.tiling_direction(),
      layout: self.layout(),
    }))
  }
}

impl_container_debug!(Workspace);
impl_common_getters!(Workspace);
impl TilingDirectionGetters for Workspace {
  /// A scrolling layout always lays its columns out horizontally.
  fn tiling_direction(&self) -> TilingDirection {
    let inner = self.0.borrow();

    match inner.layout {
      Layout::Scrolling => TilingDirection::Horizontal,
      _ => inner.tiling_direction.clone(),
    }
  }

  fn set_tiling_direction(&self, tiling_direction: TilingDirection) {
    self.0.borrow_mut().tiling_direction = tiling_direction;
  }
}

impl PositionGetters for Workspace {
  fn to_rect(&self) -> anyhow::Result<Rect> {
    self.workspace_rect_with_gap_config(&self.outer_gaps())
  }
}

impl std::fmt::Display for Workspace {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(
      f,
      "Workspace(name={}, tiling_direction={:?}, layout={:?})",
      self.config().name,
      self.tiling_direction(),
      self.layout(),
    )
  }
}

#[cfg(test)]
mod tests {
  use wm_common::GapsConfig;
  use wm_platform::{LengthValue, RectDelta};

  use super::Workspace;
  use crate::models::{
    SplitContainer, StackContainer, TilingContainer, TilingWindow,
  };

  #[test]
  fn the_single_window_gap_is_for_a_single_tile() {
    let two_windows = || {
      [(); 2]
        .map(|()| TilingWindow::mock().call().into())
        .to_vec()
    };
    let gap = |px: i32| {
      let length = LengthValue::from_px(px);
      RectDelta::new(
        length.clone(),
        length.clone(),
        length.clone(),
        length,
      )
    };
    let top_gap = |tile: TilingContainer| {
      Workspace::mock()
        .gaps_config(GapsConfig {
          outer_gap: gap(10),
          single_window_outer_gap: Some(gap(5)),
          ..GapsConfig::default()
        })
        .tiling_containers(vec![tile])
        .call()
        .outer_gaps()
        .top
    };

    let stack = StackContainer::mock()
      .tiling_containers(two_windows())
      .call();
    assert_eq!(top_gap(stack.into()), LengthValue::from_px(5));

    let split = SplitContainer::mock()
      .tiling_containers(two_windows())
      .call();
    assert_eq!(top_gap(split.into()), LengthValue::from_px(10));
  }
}
