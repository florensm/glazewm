//! What the overview shows, built from the WM's state.

use uuid::Uuid;
use wm_common::{
  EffectSet, Layout, OverviewConfig, WindowState, WorkspaceConfig,
};
use wm_platform::{
  BorderOverlayParams, Color, OverviewArea, OverviewBorder, OverviewFrame,
  OverviewScreen, OverviewStyle, OverviewWindow, OverviewWorkspace, Rect,
};

use super::OpenOverview;
use crate::{
  commands::general::{
    border_hidden_for_fullscreen, corner_scale, surrogate_effects_for,
  },
  models::{
    is_inactive_stack_child, Container, Monitor, WindowContainer,
    Workspace, WorkspaceTarget,
  },
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

/// What the overview shows: a screen per monitor, left to right.
pub(super) fn overview_frame(
  state: &WmState,
  open: &OpenOverview,
  config: &UserConfig,
) -> OverviewFrame {
  let focused = state.focused_container();
  let focused_monitor = focused
    .as_ref()
    .and_then(CommonGetters::monitor)
    .map(|monitor| monitor.id());

  let mut monitors = state.monitors();
  monitors.sort_by_key(|monitor| {
    let bounds = monitor.native_properties().bounds;
    (bounds.x(), bounds.y())
  });

  let overview = config.value.overview.preset(open.preset.as_deref());
  let looks = WindowLooks::new(state, config);
  let screens = monitors
    .iter()
    .map(|monitor| {
      let is_focused = focused_monitor == Some(monitor.id());
      let covered = covered_area(monitor, overview);
      overview_screen(state, monitor, covered, is_focused, &looks, config)
    })
    .collect();

  let look = &overview.look;
  let colors = &look.colors;

  OverviewFrame {
    screens,
    digit_workspaces: digit_workspaces(state, config),
    focused_window: focused
      .and_then(|focused| focused.as_window_container().ok())
      .map(|window| window.native().id().0),
    style: OverviewStyle {
      accent: open.accent,
      card: colors.card,
      surface: colors.surface,
      text: colors.text,
      subtext: colors.subtext,
      corner_radius: look.corner_radius.max(0.0),
      font_family: look.font_family.clone(),
      cards: overview.cards(),
      search: overview.search.clone(),
      label: colors.label.unwrap_or(colors.text),
      outline: look.outline,
      shadow: look.shadow,
      backdrop: look.backdrop,
      panel: look.panel,
    },
    // A dock takes no keyboard, so never shows the panel.
    settings: overview
      .dock
      .is_none()
      .then(|| state.overview.settings.panel(config, open))
      .flatten(),
    is_dock: overview.dock.is_some(),
  }
}

/// What `overview` covers on `monitor`: the strip it is docked in, or
/// the part of the monitor its `area` names.
fn covered_area(monitor: &Monitor, overview: &OverviewConfig) -> Rect {
  let properties = monitor.native_properties();
  match (&overview.dock, overview.area) {
    (Some(dock), _) => {
      dock.strip(&properties.working_area, properties.scale_factor)
    }
    (None, OverviewArea::Monitor) => properties.bounds,
    (None, OverviewArea::WorkArea) => monitor.working_area(),
  }
}

/// `monitor`'s screen, covering `covered`: its workspaces, the "+" card,
/// and the special workspace's card.
fn overview_screen(
  state: &WmState,
  monitor: &Monitor,
  covered: Rect,
  is_focused: bool,
  looks: &WindowLooks,
  config: &UserConfig,
) -> OverviewScreen {
  let properties = monitor.native_properties();
  let working_area = monitor.working_area();
  let area = &working_area;
  let displayed = monitor
    .displayed_workspace()
    .map(|workspace| workspace.id());

  let mut workspaces = monitor
    .workspaces()
    .iter()
    .filter(|workspace| !workspace.is_special())
    .map(|workspace| {
      workspace_card(workspace, area, displayed, looks, config)
    })
    .collect::<Vec<_>>();

  workspaces.extend(new_workspace(state, monitor, area, config));
  workspaces
    .push(special_workspace(state, area, displayed, looks, config));

  OverviewScreen {
    id: monitor.id().as_u128(),
    rect: working_area.clone(),
    bounds: covered,
    scale_factor: properties.scale_factor,
    number: monitor.index(),
    names: properties.names().map(ToString::to_string).collect(),
    is_focused,
    workspaces,
  }
}

/// `workspace`'s card, for a monitor with working `area` that displays
/// workspace `displayed`.
fn workspace_card(
  workspace: &Workspace,
  area: &Rect,
  displayed: Option<Uuid>,
  looks: &WindowLooks,
  config: &UserConfig,
) -> OverviewWorkspace {
  let workspace_config = workspace.config();

  OverviewWorkspace {
    label: workspace_label(&workspace_config),
    name: workspace_config.name,
    is_displayed: displayed == Some(workspace.id()),
    is_new: false,
    is_special: workspace.is_special(),
    content_rect: content_rect(workspace, area),
    windows: overview_windows(workspace)
      .iter()
      .map(|window| overview_window(window, looks, config))
      .collect(),
  }
}

/// The special workspace's card, shown on every monitor's screen at
/// `area`: wherever it is, or empty while it is inactive.
fn special_workspace(
  state: &WmState,
  area: &Rect,
  displayed: Option<Uuid>,
  looks: &WindowLooks,
  config: &UserConfig,
) -> OverviewWorkspace {
  let special = state.workspaces().into_iter().find(Workspace::is_special);
  let own_area = special
    .as_ref()
    .and_then(|workspace| Some(workspace.monitor()?.working_area()));

  let (Some(workspace), Some(own_area)) = (special, own_area) else {
    let special_config = config.special_workspace_config();

    return OverviewWorkspace {
      label: workspace_label(&special_config),
      name: special_config.name,
      is_special: true,
      content_rect: area.clone(),
      ..OverviewWorkspace::default()
    };
  };

  // Shown as on its own monitor, moved onto this one.
  let mut card =
    workspace_card(&workspace, &own_area, displayed, looks, config);
  translate_card(
    &mut card,
    area.x() - own_area.x(),
    area.y() - own_area.y(),
  );
  card
}

/// Moves everything `card` shows by (`dx`, `dy`).
fn translate_card(card: &mut OverviewWorkspace, dx: i32, dy: i32) {
  let translate = |rect: &Rect| {
    rect.translate_to_coordinates(rect.x() + dx, rect.y() + dy)
  };

  card.content_rect = translate(&card.content_rect);
  for window in &mut card.windows {
    window.rect = translate(&window.rect);
  }
}

/// Name shown on a workspace's card.
fn workspace_label(workspace_config: &WorkspaceConfig) -> String {
  workspace_config
    .display_name
    .clone()
    .unwrap_or_else(|| workspace_config.name.clone())
}

/// The "+" card: the workspace `move --next-empty-workspace` would
/// activate or create from `monitor`. `None` when that is an existing
/// workspace, which has a card of its own, or when there is none.
fn new_workspace(
  state: &WmState,
  monitor: &Monitor,
  area: &Rect,
  config: &UserConfig,
) -> Option<OverviewWorkspace> {
  let origin = monitor.displayed_workspace()?;
  let (name, existing) = state
    .workspace_by_target(&origin, WorkspaceTarget::NextEmpty, config)
    .ok()?;

  let name = name.filter(|_| existing.is_none())?;
  let label = config
    .value
    .workspaces
    .iter()
    .find(|workspace| workspace.name == name)
    .map_or_else(|| name.clone(), workspace_label);

  Some(OverviewWorkspace {
    name,
    label,
    is_new: true,
    content_rect: area.clone(),
    ..OverviewWorkspace::default()
  })
}

/// Workspaces named "1" to "10" without a card that the overview's digit
/// keys can still go to: inactive ones in the config.
fn digit_workspaces(state: &WmState, config: &UserConfig) -> Vec<String> {
  let inactive = config.inactive_workspace_configs(&state.workspaces());

  (1..=10)
    .map(|number: usize| number.to_string())
    .filter(|name| inactive.iter().any(|config| config.name == *name))
    .collect()
}

/// How the WM draws windows, resolved once per frame: the focused
/// window, urgent ones and the others, at each monitor's DPI scale (see
/// `corner_scale`).
struct WindowLooks {
  focused_id: Option<Uuid>,
  /// At 100% scaling, by effect set: the focused, urgent and other one.
  unscaled: [WindowLook; 3],
  /// At each other monitor scale, by effect set.
  scaled: Vec<(EffectSet, f32, WindowLook)>,
}

/// The effects the WM gives a window of an effect set.
#[derive(Clone, Copy)]
struct WindowLook {
  opacity: u8,
  border: Option<OverviewBorder>,
  corner_radius: f32,
}

const LOOK_SETS: [EffectSet; 3] =
  [EffectSet::Focused, EffectSet::Urgent, EffectSet::Other];

impl WindowLooks {
  #[allow(clippy::float_cmp)]
  fn new(state: &WmState, config: &UserConfig) -> Self {
    let look = |set, scale| {
      let (opacity, _, overlays) =
        surrogate_effects_for(set, scale, config);
      WindowLook {
        opacity,
        border: overlays.border.and_then(overview_border),
        corner_radius: config
          .value
          .window_effects
          .for_set(set)
          .window_corner_radius_px(scale),
      }
    };

    let mut scales: Vec<f32> = Vec::new();
    for monitor in state.monitors() {
      let scale = monitor.scale_factor();
      if scale != 1.0 && !scales.contains(&scale) {
        scales.push(scale);
      }
    }

    Self {
      focused_id: state.focused_container().map(|focused| focused.id()),
      unscaled: LOOK_SETS.map(|set| look(set, 1.0)),
      scaled: scales
        .into_iter()
        .flat_map(|scale| {
          LOOK_SETS.map(|set| (set, scale, look(set, scale)))
        })
        .collect(),
    }
  }

  /// `window`'s look in effect set `set`; unscaled for a scale not
  /// resolved, e.g. a monitor added since.
  #[allow(clippy::float_cmp)]
  fn of(&self, window: &WindowContainer, set: EffectSet) -> WindowLook {
    let scale = corner_scale(window);

    self
      .scaled
      .iter()
      .find(|(look_set, look_scale, _)| {
        *look_set == set && *look_scale == scale
      })
      .map_or_else(
        || match set {
          EffectSet::Focused => self.unscaled[0],
          EffectSet::Urgent => self.unscaled[1],
          EffectSet::Other => self.unscaled[2],
        },
        |(_, _, look)| *look,
      )
  }
}

/// A border as the WM's overlay draws it with `params`, if it shows.
fn overview_border(params: BorderOverlayParams) -> Option<OverviewBorder> {
  let opacity = params.opacity.clamp(0.0, 1.0);
  #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
  let alpha = (f32::from(params.color.a) * opacity).round() as u8;

  (params.width > 0.0 && alpha > 0).then_some(OverviewBorder {
    color: Color {
      a: alpha,
      ..params.color
    },
    width: params.ring_outset(),
    overlap: params.ring_inset().max(0.0),
    corner_radius: params.corner_radius.max(0.0),
  })
}

fn overview_window(
  window: &WindowContainer,
  looks: &WindowLooks,
  config: &UserConfig,
) -> OverviewWindow {
  let properties = window.native_properties();
  let is_focused = looks.focused_id == Some(window.id());
  let has_border = !border_hidden_for_fullscreen(window, config);
  let border_of =
    |set| looks.of(window, set).border.filter(|_| has_border);
  let own = looks.of(window, window.effect_set(is_focused));

  OverviewWindow {
    hwnd: window.native().id().0,
    title: properties.title.trim().to_string(),
    process_name: properties.process_name.clone(),
    // Where the layout puts it, which is also where it sits on a hidden
    // workspace.
    rect: window.to_rect().unwrap_or(properties.frame),
    is_minimized: window.state() == WindowState::Minimized,
    is_hidden_tab: is_inactive_stack_child(window),
    opacity: own.opacity,
    border: border_of(window.effect_set(false)),
    selected_border: border_of(EffectSet::Focused),
    // Windows squares a maximized window's corners.
    corner_radius: if properties.is_maximized {
      0.0
    } else {
      own.corner_radius
    },
  }
}

/// What `workspace`'s card shows of the monitor's working `area`: all of
/// it, and for a scrolling workspace its whole strip.
fn content_rect(workspace: &Workspace, area: &Rect) -> Rect {
  if workspace.layout() != Layout::Scrolling {
    return area.clone();
  }

  let Ok(workspace_rect) = workspace.to_rect() else {
    return area.clone();
  };

  let columns = workspace
    .tiling_children()
    .filter_map(|column| column.to_rect().ok());

  strip_bounds(area, &workspace_rect, columns)
}

/// `area` widened on either side by how far `columns` reach past
/// `workspace`, keeping the outer gaps at both ends of the strip.
fn strip_bounds(
  area: &Rect,
  workspace: &Rect,
  columns: impl IntoIterator<Item = Rect>,
) -> Rect {
  let (left, right) =
    columns.into_iter().fold((0, 0), |(left, right), column| {
      (
        left.max(workspace.left - column.left),
        right.max(column.right - workspace.right),
      )
    });

  Rect::from_ltrb(
    area.left - left,
    area.top,
    area.right + right,
    area.bottom,
  )
}

/// Windows of `workspace`: tiling windows in layout order, then the
/// others, which are drawn above them.
fn overview_windows(workspace: &Workspace) -> Vec<WindowContainer> {
  fn collect(container: &Container, windows: &mut Vec<WindowContainer>) {
    for child in container.children() {
      match child.as_window_container() {
        Ok(window) => windows.push(window),
        Err(_) => collect(&child, windows),
      }
    }
  }

  let mut windows = Vec::new();
  collect(&workspace.as_container(), &mut windows);

  windows.sort_by_key(|window| window.state() != WindowState::Tiling);
  windows
}

#[cfg(test)]
mod tests {
  use wm_common::WindowState;
  use wm_platform::{
    BorderGlow, BorderOverlayParams, BorderPosition, Color, Rect,
  };

  use super::{overview_border, overview_windows, strip_bounds};
  use crate::{
    models::{NonTilingWindow, SplitContainer, TilingWindow, Workspace},
    test_utils::{mock_config_with, mock_right_monitor},
    traits::{CommonGetters, WindowGetters},
  };

  fn tiling(title: &str) -> TilingWindow {
    TilingWindow::mock().title(title.to_string()).call()
  }

  fn frame(
    state: &crate::wm_state::WmState,
    config: &crate::user_config::UserConfig,
  ) -> wm_platform::OverviewFrame {
    let open = crate::overview::OpenOverview {
      preset: None,
      accent: wm_platform::Color::from_abgr(0),
    };
    super::overview_frame(state, &open, config)
  }

  #[test]
  fn windows_are_tiling_in_layout_order_then_others() {
    let split = SplitContainer::mock()
      .tiling_containers(vec![tiling("b").into(), tiling("c").into()])
      .call();

    let workspace = Workspace::mock()
      .tiling_containers(vec![
        tiling("a").into(),
        split.into(),
        tiling("d").into(),
      ])
      .non_tiling_windows(vec![
        NonTilingWindow::mock().title("floating".to_string()).call(),
        NonTilingWindow::mock()
          .title("minimized".to_string())
          .state(WindowState::Minimized)
          .call(),
      ])
      .call();

    let titles = overview_windows(&workspace)
      .iter()
      .map(|window| window.native_properties().title)
      .collect::<Vec<_>>();

    assert_eq!(titles, ["a", "b", "c", "d", "floating", "minimized"]);
  }

  #[test]
  fn each_monitor_has_a_screen_left_to_right() {
    use crate::{
      commands::container::set_focused_descendant,
      models::{Container, Monitor},
      wm_state::WmState,
    };

    let config = mock_config_with(|_| {});
    let first = Workspace::mock().name("1".to_string()).call();
    let left = Monitor::mock().workspaces(vec![first]).call();
    let second = Workspace::mock().name("2".to_string()).call();
    let right = mock_right_monitor(vec![second.clone()]);
    // Detected right to left.
    let state = WmState::mock(vec![right.clone(), left.clone()]);
    set_focused_descendant(&Container::from(second), None);

    let screens = frame(&state, &config).screens;
    let ids = screens.iter().map(|screen| screen.id).collect::<Vec<_>>();
    assert_eq!(ids, [left.id().as_u128(), right.id().as_u128()]);
    assert_eq!(
      screens
        .iter()
        .map(|screen| screen.is_focused)
        .collect::<Vec<_>>(),
      [false, true]
    );

    let names = |index: usize| {
      screens[index]
        .workspaces
        .iter()
        .filter(|card| !card.is_special && !card.is_new)
        .map(|card| (card.name.as_str(), card.is_displayed))
        .collect::<Vec<_>>()
    };
    assert_eq!(names(0), [("1", true)]);
    assert_eq!(names(1), [("2", true)]);
  }

  #[test]
  fn digits_reach_only_inactive_workspaces_without_a_card() {
    use crate::{
      commands::container::set_focused_descendant, models::Monitor,
      wm_state::WmState,
    };

    let config = mock_config_with(|_| {});
    let first = Workspace::mock().name("1".to_string()).call();
    let left = Monitor::mock().workspaces(vec![first.clone()]).call();
    let right = mock_right_monitor(vec![Workspace::mock()
      .name("2".to_string())
      .call()]);
    let state = WmState::mock(vec![left, right]);
    set_focused_descendant(&first.into(), None);

    assert_eq!(frame(&state, &config).digit_workspaces, ["3"]);
  }

  #[test]
  fn special_workspace_card_is_last_on_every_monitor() {
    use crate::{
      commands::container::set_focused_descendant, models::Monitor,
      test_utils::MOCK_MONITOR_WIDTH, wm_state::WmState,
    };

    let config = mock_config_with(|_| {});
    let window = tiling("parked");
    let special = Workspace::mock()
      .name("special".to_string())
      .is_special(true)
      .tiling_containers(vec![window.clone().into()])
      .call();
    let first = Workspace::mock().name("1".to_string()).call();
    let left = Monitor::mock()
      .workspaces(vec![special.clone(), first.clone()])
      .call();
    let right = mock_right_monitor(vec![Workspace::mock()
      .name("2".to_string())
      .call()]);
    let state = WmState::mock(vec![left, right]);
    set_focused_descendant(&first.into(), None);

    let screens = frame(&state, &config).screens;
    for screen in &screens {
      let cards = &screen.workspaces;
      let names = cards.iter().map(|card| card.name.as_str());

      assert_eq!(
        names.clone().filter(|name| *name == "special").count(),
        1
      );
      let last = cards.last().expect("cards");
      assert!(last.is_special && last.name == "special");
      assert_eq!(last.windows.len(), 1);
      assert!(!last.is_displayed, "hidden behind workspace 1");
    }

    // On the other monitor, its windows show where they would sit there.
    let rect = |index: usize| {
      screens[index].workspaces.last().expect("card").windows[0]
        .rect
        .clone()
    };
    assert_eq!(rect(1).x() - rect(0).x(), MOCK_MONITOR_WIDTH);
    assert_eq!(rect(1).y(), rect(0).y());
  }

  #[test]
  fn inactive_special_workspace_shows_an_empty_card() {
    use crate::{
      commands::container::set_focused_descendant, models::Monitor,
      wm_state::WmState,
    };

    let config = mock_config_with(|value| {
      value.special_workspace.display_name = Some("Scratch".to_string());
    });
    let first = Workspace::mock().name("1".to_string()).call();
    let monitor = Monitor::mock().workspaces(vec![first.clone()]).call();
    let state = WmState::mock(vec![monitor]);
    set_focused_descendant(&first.into(), None);

    let screens = frame(&state, &config).screens;
    let last = screens[0].workspaces.last().expect("cards");

    assert!(last.is_special && !last.is_new && last.windows.is_empty());
    assert_eq!(last.name, "special");
    assert_eq!(last.label, "Scratch");
  }

  #[test]
  fn previews_take_on_their_windows_transparency() {
    use wm_platform::OpacityValue;

    use crate::{
      commands::container::set_focused_descendant, models::Monitor,
      wm_state::WmState,
    };

    let config = mock_config_with(|value| {
      let transparency =
        &mut value.window_effects.other_windows.transparency;
      transparency.enabled = true;
      transparency.opacity = OpacityValue::from_alpha(128);
    });
    let (focused, other) = (tiling("focused"), tiling("other"));
    let first = Workspace::mock()
      .name("1".to_string())
      .tiling_containers(vec![focused.clone().into(), other.into()])
      .call();
    let state =
      WmState::mock(vec![Monitor::mock().workspaces(vec![first]).call()]);
    set_focused_descendant(&focused.into(), None);

    let screens = frame(&state, &config).screens;
    let windows = &screens[0].workspaces[0].windows;
    let opacities = windows
      .iter()
      .map(|window| (window.title.as_str(), window.opacity))
      .collect::<Vec<_>>();

    assert_eq!(opacities, [("focused", 255), ("other", 128)]);
  }

  #[test]
  fn windows_carry_the_borders_their_overlays_draw() {
    use wm_common::BorderColorSource;
    use wm_platform::LengthValue;

    use crate::{
      commands::container::set_focused_descendant, models::Monitor,
      wm_state::WmState,
    };

    let config = mock_config_with(|value| {
      let effects = &mut value.window_effects;
      for (border, color) in [
        (&mut effects.focused_window.border, "#ff0000"),
        (&mut effects.other_windows.border, "#00ff00"),
      ] {
        border.enabled = true;
        border.color = BorderColorSource::Value(color.to_string());
        border.width = LengthValue::from_px(2);
      }
    });
    let (focused, other) = (tiling("focused"), tiling("other"));
    let first = Workspace::mock()
      .name("1".to_string())
      .tiling_containers(vec![focused.clone().into(), other.into()])
      .call();
    let state =
      WmState::mock(vec![Monitor::mock().workspaces(vec![first]).call()]);
    set_focused_descendant(&focused.into(), None);

    let screens = frame(&state, &config).screens;
    let windows = &screens[0].workspaces[0].windows;
    let colors = |border: Option<wm_platform::OverviewBorder>| {
      border.map(|border| (border.color.r, border.color.g, border.width))
    };

    // The unfocused look, and the focused one for when it's picked.
    for window in windows {
      assert_eq!(colors(window.border), Some((0, 255, 2.0)));
      assert_eq!(colors(window.selected_border), Some((255, 0, 2.0)));
    }
  }

  #[test]
  fn a_border_over_its_windows_edge_only_reaches_in() {
    let params = BorderOverlayParams {
      color: Color::from_abgr(0xFF00_0000),
      position: BorderPosition::Inside,
      width: 1.0,
      overlap: 0.0,
      corner_radius: 8.0,
      opacity: 1.0,
      highlight: 0.0,
      rim: 0.0,
      glow: BorderGlow::default(),
      reserve: 0.0,
    };

    let border = overview_border(params).expect("a visible border");
    assert_eq!((border.width, border.overlap), (0.0, 1.0));
  }

  #[test]
  fn strip_bounds_widen_the_area_by_the_overflow() {
    let area = Rect::from_ltrb(0, 0, 1920, 1040);
    let workspace = Rect::from_ltrb(10, 10, 1910, 1030);

    // Scrolled 500px into a strip of three 950px-wide columns.
    let columns = [
      Rect::from_xy(-490, 10, 950, 1020),
      Rect::from_xy(470, 10, 950, 1020),
      Rect::from_xy(1430, 10, 950, 1020),
    ];

    assert_eq!(
      strip_bounds(&area, &workspace, columns),
      Rect::from_ltrb(-500, 0, 2390, 1040)
    );
  }

  #[test]
  fn strip_bounds_are_the_area_when_everything_fits() {
    let area = Rect::from_ltrb(0, 0, 1920, 1040);
    let workspace = Rect::from_ltrb(10, 10, 1910, 1030);

    assert_eq!(strip_bounds(&area, &workspace, []), area);
    assert_eq!(
      strip_bounds(&area, &workspace, [Rect::from_xy(10, 10, 900, 1020)]),
      area
    );
  }

  /// With space reserved on every edge (app bars, the taskbar), the
  /// overview covers the whole monitor, its cards show the working area,
  /// and a tiled window shows where it really is in it.
  #[test]
  fn a_shrunk_working_area_is_shown_inside_the_covered_monitor() {
    use wm_common::WindowState;

    use crate::{
      commands::container::set_focused_descendant,
      layout::{attach, insertion_target},
      models::Monitor,
      test_utils::{MOCK_MONITOR_HEIGHT, MOCK_MONITOR_WIDTH},
      traits::PositionGetters,
      wm_state::WmState,
    };

    let config = mock_config_with(|_| {});
    let bounds =
      Rect::from_xy(0, 0, MOCK_MONITOR_WIDTH, MOCK_MONITOR_HEIGHT);
    let working_area = Rect::from_ltrb(
      bounds.left + 14,
      bounds.top + 42,
      bounds.right - 14,
      bounds.bottom - 14,
    );
    let workspace = Workspace::mock().name("1".to_string()).call();
    let monitor = Monitor::mock()
      .bounds(bounds.clone())
      .working_area(working_area.clone())
      .workspaces(vec![workspace.clone()])
      .call();
    let state = WmState::mock(vec![monitor]);

    let window = tiling("a");
    let insertion =
      insertion_target(&WindowState::Tiling, false, &state).unwrap();
    attach(&window.clone().into(), &insertion, &config).unwrap();
    set_focused_descendant(&window.clone().into(), None);

    let screens = frame(&state, &config).screens;
    let screen = &screens[0];
    assert_eq!(screen.bounds, bounds);
    assert_eq!(screen.rect, working_area);

    let card = screen
      .workspaces
      .iter()
      .find(|card| card.name == "1")
      .expect("card of workspace 1");
    assert_eq!(card.content_rect, working_area);

    // The window lies where the layout put it, inside the working area,
    // the reserved space counted once.
    let real = window.to_rect().unwrap();
    let shown = &card.windows[0].rect;
    assert_eq!(*shown, real);
    assert!(
      shown.left >= working_area.left
        && shown.top >= working_area.top
        && shown.right <= working_area.right
        && shown.bottom <= working_area.bottom,
      "{shown:?} not in {working_area:?}"
    );
  }

  #[test]
  fn the_work_area_option_covers_only_the_working_area() {
    use wm_platform::OverviewArea;

    use crate::{models::Monitor, wm_state::WmState};

    let config = mock_config_with(|config| {
      config.overview.area = OverviewArea::WorkArea;
    });
    let bounds = Rect::from_xy(0, 0, 1920, 1080);
    let working_area = Rect::from_ltrb(0, 40, 1920, 1080);
    let monitor = Monitor::mock()
      .bounds(bounds)
      .working_area(working_area.clone())
      .workspaces(vec![Workspace::mock().name("1".to_string()).call()])
      .call();
    let state = WmState::mock(vec![monitor]);

    let frame = frame(&state, &config);
    assert_eq!(frame.screens[0].bounds, working_area);
    assert!(!frame.is_dock);
  }

  #[test]
  fn a_dock_covers_its_strip_and_its_cards_show_the_rest() {
    use wm_common::WindowState;
    use wm_platform::{OverviewDock, OverviewDockEdge};

    use crate::{
      commands::container::set_focused_descendant,
      layout::{attach, insertion_target},
      models::Monitor,
      traits::PositionGetters,
      wm_state::WmState,
    };

    let dock = OverviewDock {
      edge: OverviewDockEdge::Right,
      size: 300.0,
    };
    let config = mock_config_with(|config| {
      config.overview.dock = Some(dock);
    });
    let working_area = Rect::from_ltrb(0, 40, 1920, 1080);
    let workspace = Workspace::mock().name("1".to_string()).call();
    let monitor = Monitor::mock()
      .bounds(Rect::from_xy(0, 0, 1920, 1080))
      .working_area(working_area.clone())
      .workspaces(vec![workspace])
      .call();
    let scale_factor = monitor.scale_factor();
    assert!(monitor.set_dock(Some(dock)));
    let state = WmState::mock(vec![monitor]);

    let window = tiling("a");
    let insertion =
      insertion_target(&WindowState::Tiling, false, &state).unwrap();
    attach(&window.clone().into(), &insertion, &config).unwrap();
    set_focused_descendant(&window.clone().into(), None);

    let frame = frame(&state, &config);
    let (strip, rest) = (
      dock.strip(&working_area, scale_factor),
      dock.rest(&working_area, scale_factor),
    );
    let screen = &frame.screens[0];
    assert!(frame.is_dock);
    assert!(frame.settings.is_none());
    assert_eq!(screen.bounds, strip);
    assert_eq!(screen.rect, rest);

    // The window tiles beside the dock, never under it.
    let real = window.to_rect().unwrap();
    assert!(
      real.intersection(&strip).is_none(),
      "{real:?} under {strip:?}"
    );
    assert!(
      real.left >= rest.left && real.right <= rest.right,
      "{real:?} not in {rest:?}"
    );
  }

  #[test]
  fn content_of_a_scrolling_workspace_is_its_whole_strip() {
    use wm_common::{Layout, ParsedConfig, WindowState};

    use super::content_rect;
    use crate::{
      commands::container::set_focused_descendant,
      layout::{attach, insertion_target},
      models::Monitor,
      traits::PositionGetters,
      user_config::UserConfig,
      wm_state::WmState,
    };

    let config = UserConfig::from_parsed(ParsedConfig::default());
    let workspace = Workspace::mock().layout(Layout::Scrolling).call();
    let monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();
    let state = WmState::mock(vec![monitor]);

    let windows = [tiling("a"), tiling("b"), tiling("c")];
    for window in &windows {
      let insertion =
        insertion_target(&WindowState::Tiling, false, &state).unwrap();
      attach(&window.clone().into(), &insertion, &config).unwrap();
      set_focused_descendant(&window.clone().into(), None);
    }

    let area = workspace.to_rect().unwrap();
    let content = content_rect(&workspace, &area);
    let last = windows[2].to_rect().unwrap();

    assert_eq!(content.left, area.left);
    assert_eq!(content.right, last.right);
    assert!(content.right > area.right);
  }
}
