use std::{
  cell::{Ref, RefCell, RefMut},
  collections::VecDeque,
  rc::Rc,
};

use anyhow::Context;
use uuid::Uuid;
use wm_common::{ContainerDto, MonitorDto};
use wm_platform::{Display, MonitorSelector, OverviewDock, Rect};

use crate::{
  impl_common_getters, impl_container_debug,
  models::{
    Container, DirectionContainer, NativeMonitorProperties,
    TilingContainer, WindowContainer, Workspace,
  },
  traits::{CommonGetters, PositionGetters},
};

#[derive(Clone)]
pub struct Monitor(Rc<RefCell<MonitorInner>>);

struct MonitorInner {
  id: Uuid,
  parent: Option<Container>,
  children: VecDeque<Container>,
  child_focus_order: VecDeque<Uuid>,
  native: Display,
  native_properties: NativeMonitorProperties,
  dock: Option<OverviewDock>,
}

impl Monitor {
  pub fn new(
    native_display: Display,
    native_properties: NativeMonitorProperties,
  ) -> Self {
    let monitor = MonitorInner {
      id: Uuid::new_v4(),
      parent: None,
      children: VecDeque::new(),
      child_focus_order: VecDeque::new(),
      native: native_display,
      native_properties,
      dock: None,
    };

    Self(Rc::new(RefCell::new(monitor)))
  }

  pub fn native(&self) -> Display {
    self.0.borrow().native.clone()
  }

  pub fn set_native(&self, native: Display) {
    self.0.borrow_mut().native = native;
  }

  pub fn native_properties(&self) -> NativeMonitorProperties {
    self.0.borrow().native_properties.clone()
  }

  /// The monitor's DPI scale, e.g. `1.5` at 150%, without cloning its
  /// other properties.
  pub fn scale_factor(&self) -> f32 {
    self.0.borrow().native_properties.scale_factor
  }

  pub fn set_native_properties(
    &self,
    native_properties: NativeMonitorProperties,
  ) {
    self.0.borrow_mut().native_properties = native_properties;
  }

  /// Whether `selector` refers to it, and maybe to others too.
  pub fn matches(&self, selector: &MonitorSelector) -> bool {
    selector
      .matches(self.index(), self.0.borrow().native_properties.names())
  }

  /// Whether `selector` refers to it where only one monitor can be meant,
  /// e.g. for `bind_to_monitor`: the leftmost that matches.
  pub fn is_first_match(&self, selector: &MonitorSelector) -> bool {
    self.matches(selector)
      && !self
        .prev_siblings()
        .filter_map(|sibling| sibling.as_monitor().cloned())
        .any(|monitor| monitor.matches(selector))
  }

  /// Where its windows tile: its working area, less the strip of the
  /// overview docked on it, if any.
  pub fn working_area(&self) -> Rect {
    let inner = self.0.borrow();
    let properties = &inner.native_properties;
    match &inner.dock {
      Some(dock) => {
        dock.rest(&properties.working_area, properties.scale_factor)
      }
      None => properties.working_area.clone(),
    }
  }

  /// Docks an overview on it, or none. Returns whether that changed.
  pub fn set_dock(&self, dock: Option<OverviewDock>) -> bool {
    let mut inner = self.0.borrow_mut();
    let is_changed = inner.dock != dock;
    inner.dock = dock;
    is_changed
  }

  pub fn displayed_workspace(&self) -> Option<Workspace> {
    self
      .child_focus_order()
      .next()
      .and_then(|child| child.as_workspace().cloned())
  }

  pub fn workspaces(&self) -> Vec<Workspace> {
    self
      .children()
      .into_iter()
      .filter_map(|container| container.as_workspace().cloned())
      .collect()
  }

  /// Whether there is a difference in DPI between this monitor and the
  /// parent monitor of another container.
  pub fn has_dpi_difference(
    &self,
    other: &Container,
  ) -> anyhow::Result<bool> {
    let dpi = self.native_properties().dpi;

    let other_dpi = other
      .monitor()
      .map(|monitor| monitor.native_properties().dpi)
      .context("Failed to get DPI of other monitor.")?;

    Ok(dpi != other_dpi)
  }

  pub fn to_dto(&self) -> anyhow::Result<ContainerDto> {
    let rect = self.to_rect()?;
    let children = self
      .children()
      .iter()
      .map(CommonGetters::to_dto)
      .try_collect()?;

    Ok(ContainerDto::Monitor(MonitorDto {
      id: self.id(),
      parent_id: self.parent().map(|parent| parent.id()),
      children,
      child_focus_order: self.0.borrow().child_focus_order.clone().into(),
      has_focus: self.has_focus(None),
      width: rect.width(),
      height: rect.height(),
      x: rect.x(),
      y: rect.y(),
      dpi: self.native_properties().dpi,
      scale_factor: self.native_properties().scale_factor,
      handle: Some(self.native_properties().handle),
      device_name: self.native_properties().device_name,
      device_path: self.native_properties().device_path,
      hardware_id: self.native_properties().hardware_id,
      working_rect: self.working_area(),
    }))
  }
}

impl_container_debug!(Monitor);
impl_common_getters!(Monitor);

impl PositionGetters for Monitor {
  fn to_rect(&self) -> anyhow::Result<Rect> {
    Ok(self.0.borrow().native_properties.bounds.clone())
  }
}

impl std::fmt::Display for Monitor {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let properties = self.native_properties();

    write!(
      f,
      "Monitor(device_name={}, hardware_id={})",
      properties.device_name,
      properties.hardware_id.as_deref().unwrap_or("none"),
    )
  }
}

#[cfg(test)]
mod tests {
  use wm_common::{GapsConfig, MonitorGapsConfig};
  use wm_platform::{LengthValue, MonitorSelector, RectDelta};

  use crate::{
    commands::container::{attach_container, move_container_within_tree},
    models::{Monitor, NativeMonitorProperties, Workspace},
    test_utils::{mock_config_with, mock_right_monitor},
    traits::{CommonGetters, PositionGetters},
    wm_state::WmState,
  };

  /// Two monitors of one model, left to right.
  fn twins() -> (WmState, [Monitor; 2]) {
    let monitors = [Monitor::mock().call(), mock_right_monitor(vec![])];
    for (monitor, device_name) in
      monitors.iter().zip([r"\\.\DISPLAY2", r"\\.\DISPLAY1"])
    {
      monitor.set_native_properties(NativeMonitorProperties {
        hardware_id: Some("DEL40A3".to_string()),
        device_name: device_name.to_string(),
        ..monitor.native_properties()
      });
    }
    (WmState::mock(monitors.to_vec()), monitors)
  }

  #[test]
  fn one_monitor_is_meant_by_what_may_match_several() {
    let (state, [left, right]) = twins();
    let selector =
      |text: &str| text.parse::<MonitorSelector>().expect("a selector");

    let model = selector("DEL40A3");
    assert!(left.matches(&model) && right.matches(&model));
    assert!(left.is_first_match(&model) && !right.is_first_match(&model));

    for (text, monitor) in [
      ("DEL40A3", &left),
      ("0", &left),
      ("1", &right),
      ("DISPLAY1", &right),
    ] {
      let selector = selector(text);
      assert!(monitor.is_first_match(&selector), "{text}");
      let found = state.monitor_by_selector(&selector);
      assert_eq!(found.map(|found| found.id()), Some(monitor.id()));
    }
    assert!(state.monitor_by_selector(&selector("GSM5B55")).is_none());
  }

  #[test]
  fn a_workspace_has_the_outer_gaps_of_the_monitor_it_is_on() {
    let gap = |px: i32| {
      let length = LengthValue::from_px(px);
      RectDelta::new(
        length.clone(),
        length.clone(),
        length.clone(),
        length,
      )
    };
    let workspace = Workspace::mock()
      .gaps_config(GapsConfig {
        outer_gap: gap(10),
        monitors: vec![MonitorGapsConfig {
          monitor: MonitorSelector::Name("DISPLAY1".to_string()),
          outer_gap: Some(gap(50)),
          single_window_outer_gap: None,
        }],
        ..GapsConfig::default()
      })
      .call();
    let left_gap = |monitor: &Monitor| {
      let rects = (workspace.to_rect(), monitor.to_rect());
      let (Ok(workspace_rect), Ok(monitor_rect)) = rects else {
        panic!("expected both rects");
      };
      let widest = workspace.max_workspace_rect().expect("a rect");
      assert_eq!(widest, workspace_rect);
      workspace_rect.left - monitor_rect.left
    };

    let (state, [left, right]) = twins();
    attach_container(
      &workspace.clone().into(),
      &left.clone().into(),
      None,
    )
    .expect("a workspace on the left");
    assert_eq!(left_gap(&left), 10);

    move_container_within_tree(
      &workspace.clone().into(),
      &right.clone().into(),
      0,
      &state,
    )
    .expect("a workspace on the right");
    assert_eq!(left_gap(&right), 50);
  }

  #[test]
  fn a_monitor_is_given_the_workspaces_bound_to_its_name() {
    let (_state, [left, right]) = twins();
    let config = mock_config_with(|value| {
      value.workspaces[1].bind_to_monitor = "display1".parse().ok();
      value.workspaces[2].bind_to_monitor = "DEL40A3".parse().ok();
    });

    let name = |monitor| {
      config
        .workspace_config_for_monitor(monitor, &[])
        .map(|config| config.name.as_str())
    };
    assert_eq!(name(&left), Some("3"));
    assert_eq!(name(&right), Some("2"));
  }
}
