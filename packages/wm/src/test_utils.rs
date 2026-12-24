//! Test utilities for creating mock container instances.
//!
//! This module provides default values and helper functions used by the
//! mock builders in the model modules.

use std::{collections::HashMap, mem::ManuallyDrop};

use bon::bon;
use uuid::Uuid;
use wm_common::{
  FloatingStateConfig, GapsConfig, Layout, ParsedConfig,
  ScrollingLayoutConfig, TabBarPosition, TilingDirection, WindowState,
  WorkspaceConfig,
};
use wm_platform::{Display, LengthValue, NativeWindow, Rect, RectDelta};

use crate::{
  commands::container::{attach_container, set_focused_descendant},
  models::{
    Monitor, NativeMonitorProperties, NativeWindowProperties,
    NonTilingWindow, SplitContainer, StackContainer, TilingContainer,
    TilingWindow, Workspace,
  },
  traits::{CommonGetters, PositionGetters, TilingSizeGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub const MOCK_MONITOR_WIDTH: i32 = 1680;
pub const MOCK_MONITOR_HEIGHT: i32 = 1050;
pub const MOCK_TASKBAR_HEIGHT: i32 = 50;
pub const MOCK_DPI: u32 = 96;
pub const MOCK_SCALE_FACTOR: f32 = 1.0;
pub const MOCK_WINDOW_WIDTH: i32 = 300;
pub const MOCK_WINDOW_HEIGHT: i32 = 200;

pub fn mock_bounds() -> Rect {
  Rect::from_xy(0, 0, MOCK_MONITOR_WIDTH, MOCK_MONITOR_HEIGHT)
}

pub fn mock_working_area() -> Rect {
  Rect::from_xy(
    0,
    0,
    MOCK_MONITOR_WIDTH,
    MOCK_MONITOR_HEIGHT - MOCK_TASKBAR_HEIGHT,
  )
}

pub fn mock_window_rect() -> Rect {
  Rect::from_xy(0, 0, MOCK_WINDOW_WIDTH, MOCK_WINDOW_HEIGHT)
}

pub fn mock_border_delta() -> RectDelta {
  RectDelta::zero()
}

/// Plain configs for workspaces with the given names.
pub fn mock_workspace_configs(names: &[&str]) -> Vec<WorkspaceConfig> {
  names
    .iter()
    .map(|name| WorkspaceConfig {
      name: (*name).to_string(),
      display_name: None,
      bind_to_monitor: None,
      keep_alive: false,
      layout: None,
    })
    .collect()
}

/// Config with every setting at its default.
pub fn mock_config() -> UserConfig {
  UserConfig::from_parsed(ParsedConfig::default())
}

/// Config declaring workspaces "1" to "3", with `value` changed by `edit`.
pub fn mock_config_with(
  edit: impl FnOnce(&mut ParsedConfig),
) -> UserConfig {
  let mut value = ParsedConfig {
    workspaces: mock_workspace_configs(&["1", "2", "3"]),
    ..ParsedConfig::default()
  };
  edit(&mut value);
  UserConfig::from_parsed(value)
}

/// A monitor to the right of the default mock monitor, showing
/// `workspaces`.
pub fn mock_right_monitor(workspaces: Vec<Workspace>) -> Monitor {
  let bounds = Rect::from_xy(
    MOCK_MONITOR_WIDTH,
    0,
    MOCK_MONITOR_WIDTH,
    MOCK_MONITOR_HEIGHT,
  );
  Monitor::mock()
    .bounds(bounds.clone())
    .working_area(bounds)
    .workspaces(workspaces)
    .call()
}

/// Gaps with a 20px inner gap, so adjacent containers are told apart.
pub fn mock_inner_gaps() -> GapsConfig {
  GapsConfig {
    inner_gap: LengthValue::from_px(20),
    ..GapsConfig::default()
  }
}

/// Config like `mock_config`, with `mock_inner_gaps`.
pub fn mock_gapped_config() -> UserConfig {
  let mut config = mock_config();
  config.value.gaps = mock_inner_gaps();
  config
}

/// Tiling window with `mock_inner_gaps`.
pub fn mock_gapped_window() -> TilingWindow {
  TilingWindow::mock().gaps_config(mock_inner_gaps()).call()
}

/// Vertical split of `rows` with `mock_inner_gaps`.
pub fn mock_gapped_column(rows: Vec<TilingContainer>) -> SplitContainer {
  SplitContainer::mock()
    .tiling_direction(TilingDirection::Vertical)
    .gaps_config(mock_inner_gaps())
    .tiling_containers(rows)
    .call()
}

/// Scrolling workspace of a window, a two-row column and a window, with
/// the column's bottom row focused. Returns the windows left to right, top
/// to bottom.
pub fn scrolling_column_setup() -> (WmState, Workspace, [TilingWindow; 4])
{
  let windows = [
    TilingWindow::mock().call(),
    TilingWindow::mock().call(),
    TilingWindow::mock().call(),
    TilingWindow::mock().call(),
  ];
  let [first, top, bottom, last] = windows.clone();
  let column = SplitContainer::mock()
    .tiling_direction(TilingDirection::Vertical)
    .tiling_containers(vec![top.into(), bottom.clone().into()])
    .call();
  let workspace = Workspace::mock()
    .layout(Layout::Scrolling)
    .tiling_containers(vec![first.into(), column.into(), last.into()])
    .call();
  let state = WmState::mock(vec![Monitor::mock()
    .workspaces(vec![workspace.clone()])
    .call()]);
  set_focused_descendant(&bottom.into(), None);

  (state, workspace, windows)
}

/// State with a monitor showing the first of `workspaces`, never dropped,
/// which would restore its mock windows via Win32 calls.
pub fn mock_state(workspaces: Vec<Workspace>) -> ManuallyDrop<WmState> {
  let monitor = Monitor::mock().workspaces(workspaces).call();
  ManuallyDrop::new(WmState::mock(vec![monitor]))
}

/// Rect of every window of `workspace`, by id.
pub fn window_rects(workspace: &Workspace) -> HashMap<Uuid, Rect> {
  workspace
    .descendants()
    .filter_map(|container| container.as_window_container().ok())
    .map(|window| (window.id(), window.to_rect().unwrap()))
    .collect()
}

/// Whether `a` and `b` are the same but for rounding.
pub fn is_near(a: &Rect, b: &Rect) -> bool {
  [
    a.left - b.left,
    a.top - b.top,
    a.right - b.right,
    a.bottom - b.bottom,
  ]
  .iter()
  .all(|difference| difference.abs() <= 1)
}

/// Asserts that every window of `workspace` is where `before` has it.
#[track_caller]
pub fn assert_unmoved(
  workspace: &Workspace,
  before: &HashMap<Uuid, Rect>,
) {
  let after = window_rects(workspace);
  assert_eq!(after.len(), before.len());

  for (id, rect) in after {
    assert!(
      is_near(&rect, &before[&id]),
      "{:?} -> {rect:?}",
      before[&id]
    );
  }
}

/// Ids of `container`'s children, in order.
pub fn child_ids(container: &impl CommonGetters) -> Vec<Uuid> {
  container.children().iter().map(CommonGetters::id).collect()
}

#[bon]
impl Monitor {
  #[builder]
  pub fn mock(
    #[builder(default = String::new())] device_name: String,
    #[builder(default = mock_bounds())] bounds: Rect,
    #[builder(default = mock_working_area())] working_area: Rect,
    #[builder(default = MOCK_DPI)] dpi: u32,
    #[builder(default = MOCK_SCALE_FACTOR)] scale_factor: f32,
    #[builder(default = Display::mock())] native: Display,
    #[builder(default = vec![])] workspaces: Vec<Workspace>,
  ) -> Self {
    let properties = NativeMonitorProperties::mock()
      .device_name(device_name)
      .bounds(bounds)
      .working_area(working_area)
      .dpi(dpi)
      .scale_factor(scale_factor)
      .call();

    let monitor = Self::new(native, properties);

    for workspace in workspaces {
      attach_container(&workspace.into(), &monitor.clone().into(), None)
        .unwrap();
    }

    monitor
  }
}

#[bon]
impl NativeMonitorProperties {
  #[builder]
  pub fn mock(
    #[builder(default = String::new())] device_name: String,
    #[builder(default = mock_bounds())] bounds: Rect,
    #[builder(default = mock_working_area())] working_area: Rect,
    #[builder(default = MOCK_DPI)] dpi: u32,
    #[builder(default = MOCK_SCALE_FACTOR)] scale_factor: f32,
  ) -> Self {
    Self {
      device_name,
      bounds,
      working_area,
      dpi,
      scale_factor,
      handle: 0,
      hardware_id: None,
      device_path: None,
    }
  }
}

#[bon]
impl NativeWindowProperties {
  #[builder]
  pub fn mock(
    #[builder(default = String::new())] title: String,
    #[builder(default = String::new())] process_name: String,
    #[builder(default = mock_window_rect())] frame: Rect,
    #[builder(default = false)] is_minimized: bool,
    #[builder(default = false)] is_maximized: bool,
    #[builder(default = true)] is_resizable: bool,
  ) -> Self {
    Self {
      title,
      process_name,
      frame,
      is_minimized,
      is_maximized,
      is_resizable,
      class_name: String::new(),
      shadow_borders: mock_border_delta(),
      min_width: 0,
    }
  }
}

#[bon]
impl NonTilingWindow {
  #[builder]
  pub fn mock(
    #[builder(default = String::new())] title: String,
    #[builder(default = String::new())] process_name: String,
    #[builder(default = mock_window_rect())] floating_placement: Rect,
    #[builder(default = WindowState::Floating(FloatingStateConfig::default()))]
    state: WindowState,
    #[builder(default = NativeWindow::mock())] native: NativeWindow,
  ) -> Self {
    let properties = NativeWindowProperties::mock()
      .title(title)
      .process_name(process_name)
      .frame(floating_placement.clone())
      .call();

    Self::new(
      None,
      native,
      properties,
      state,
      None,
      mock_border_delta(),
      None,
      floating_placement,
      false,
      vec![],
      None,
    )
  }
}

#[bon]
impl SplitContainer {
  #[builder]
  #[allow(clippy::cast_precision_loss)]
  pub fn mock(
    #[builder(default = TilingDirection::Horizontal)]
    tiling_direction: TilingDirection,
    #[builder(default = GapsConfig::default())] gaps_config: GapsConfig,
    #[builder(default = vec![])] tiling_containers: Vec<TilingContainer>,
  ) -> Self {
    let split = Self::new(tiling_direction, gaps_config);

    for child in tiling_containers {
      attach_container(&child.into(), &split.clone().into(), None)
        .unwrap();
    }

    split
  }
}

#[bon]
impl StackContainer {
  #[builder]
  pub fn mock(
    name: Option<String>,
    #[builder(default = LengthValue::from_px(0))]
    tab_bar_height: LengthValue,
    #[builder(default = vec![])] tiling_containers: Vec<TilingContainer>,
  ) -> Self {
    let stack = Self::new(
      GapsConfig::default(),
      tab_bar_height,
      TabBarPosition::Top,
    );

    if let Some(name) = name {
      stack.set_name(name);
    }

    for child in tiling_containers {
      attach_container(&child.into(), &stack.clone().into(), None)
        .unwrap();
    }

    stack
  }
}

#[bon]
impl TilingWindow {
  #[builder]
  pub fn mock(
    #[builder(default = 1.0)] tiling_size: f32,
    #[builder(default = String::new())] title: String,
    #[builder(default = String::new())] process_name: String,
    #[builder(default = mock_window_rect())] floating_placement: Rect,
    #[builder(default = GapsConfig::default())] gaps_config: GapsConfig,
    #[builder(default = NativeWindow::mock())] native: NativeWindow,
  ) -> Self {
    let properties = NativeWindowProperties::mock()
      .title(title)
      .process_name(process_name)
      .frame(floating_placement.clone())
      .call();

    let window = Self::new(
      None,
      native,
      properties,
      None,
      mock_border_delta(),
      floating_placement,
      false,
      gaps_config,
      vec![],
      None,
    );

    window.set_tiling_size(tiling_size);

    window
  }
}

#[bon]
impl Workspace {
  #[builder]
  pub fn mock(
    #[builder(default = "1".to_string())] name: String,
    display_name: Option<String>,
    #[builder(default = TilingDirection::Horizontal)]
    tiling_direction: TilingDirection,
    #[builder(default = GapsConfig::default())] gaps_config: GapsConfig,
    #[builder(default)] layout: Layout,
    #[builder(default)] is_special: bool,
    #[builder(default = vec![])] tiling_containers: Vec<TilingContainer>,
    #[builder(default = vec![])] non_tiling_windows: Vec<NonTilingWindow>,
  ) -> Self {
    let config = WorkspaceConfig {
      name,
      display_name,
      bind_to_monitor: None,
      keep_alive: false,
      layout: None,
    };

    let workspace = Self::new(
      config,
      gaps_config,
      tiling_direction,
      layout,
      ScrollingLayoutConfig::default(),
      is_special,
    );

    for child in tiling_containers {
      attach_container(&child.into(), &workspace.clone().into(), None)
        .unwrap();
    }

    for child in non_tiling_windows {
      attach_container(&child.into(), &workspace.clone().into(), None)
        .unwrap();
    }

    workspace
  }
}

impl WmState {
  /// Creates a `WmState` whose root holds `monitors`, with channels whose
  /// receiving ends are dropped.
  pub fn mock(monitors: Vec<Monitor>) -> Self {
    let (event_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (exit_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (animation_tick_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (overview_action_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (tab_action_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (guarded_click_tx, _) = tokio::sync::mpsc::unbounded_channel();

    let state = Self::new(
      wm_platform::Dispatcher::mock(),
      event_tx,
      exit_tx,
      animation_tick_tx,
      overview_action_tx,
      tab_action_tx,
      guarded_click_tx,
    );

    for monitor in monitors {
      attach_container(
        &monitor.into(),
        &state.root_container.clone().into(),
        None,
      )
      .unwrap();
    }

    state
  }
}
