use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use wm_platform::{
  BackdropOverlayParams, BorderGlow, BorderOverlayParams, Color,
  CornerStyle, GrabModifier, Key, Keybinding, LengthUnit, LengthValue,
  OpacityValue, OverviewEffects, OverviewLayout, OverviewLayoutMode,
  OverviewNamedLayout, OverviewSwitchStyle, OverviewV2Style,
  OverviewWallpaperStyle, OverviewWindowHighlight, OverviewZoomStyle,
  ParticleEffects, ParticleLook, RectDelta,
};

use crate::{app_command::InvokeCommand, Layout};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct ParsedConfig {
  pub animations: AnimationsConfig,
  pub binding_modes: Vec<BindingModeConfig>,
  pub gaps: GapsConfig,
  pub general: GeneralConfig,
  pub keybindings: Vec<KeybindingConfig>,
  pub layouts: LayoutsConfig,
  pub overview: OverviewConfig,
  pub special_workspace: SpecialWorkspaceConfig,
  pub stack: StackConfig,
  pub window_behavior: WindowBehaviorConfig,
  pub window_effects: WindowEffectsConfig,
  pub window_rules: Vec<WindowRuleConfig>,
  pub workspaces: Vec<WorkspaceConfig>,
}

/// Position of the stack tab bar relative to the stack content.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TabBarPosition {
  #[default]
  Top,
  Bottom,
}

/// Where a window added to a stack is placed among its tabs.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq,
)]
#[serde(rename_all = "snake_case")]
pub enum NewTabPosition {
  /// After the last tab.
  #[default]
  End,
  /// Right after the active tab.
  AfterActive,
}

/// Configuration for stacks and their tab bar.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct StackConfig {
  /// Height of the tab bar (0 = disabled).
  pub tab_bar_height: LengthValue,

  /// Whether the tab bar appears above or below the stack content.
  pub tab_bar_position: TabBarPosition,

  /// Background of the tab bar strip. Always drawn opaque.
  pub tab_bar_background: BorderColorSource,

  /// Background of the active tab's highlight.
  pub tab_active_background: BorderColorSource,

  /// Background of a hovered inactive tab.
  pub tab_hover_background: BorderColorSource,

  /// Background of an inactive tab whose window requests attention.
  pub tab_urgent_background: BorderColorSource,

  /// Background of inactive tabs. Transparent by default, so they show
  /// the strip.
  pub tab_inactive_background: BorderColorSource,

  /// Text color of the active tab.
  pub tab_text_color: BorderColorSource,

  /// Text color of inactive tabs.
  pub tab_inactive_text_color: BorderColorSource,

  /// Font family of tab titles; Segoe UI when it isn't installed.
  pub tab_font_family: String,

  /// Font size of tab titles.
  pub tab_font_size: LengthValue,

  /// Corner radius of the tab highlights and the strip's outer corners. A
  /// strip inside a window border follows the border's corners instead.
  pub tab_corner_radius: LengthValue,

  /// Narrowest a tab gets before the bar scrolls. Below about 60px, tabs
  /// only show their icon.
  pub tab_min_width: LengthValue,

  /// Widest a tab gets (0 = tabs share the whole bar).
  pub tab_max_width: LengthValue,

  /// Whether tabs show their window's icon.
  pub show_tab_icons: bool,

  /// Whether tab titles are prefixed with their position ("1. Title").
  pub show_tab_numbers: bool,

  /// When tabs show a close button.
  pub tab_close_button: TabCloseButton,

  /// Regex replacements applied to window titles before they are shown on
  /// tabs, in order.
  pub tab_title_overrides: Vec<TabTitleOverride>,

  /// Rules that put matching windows into a named stack as they open.
  pub auto_stack: Vec<AutoStackRuleConfig>,

  /// Whether a new tiling window opened while a stacked window has focus
  /// joins that stack. Otherwise it is tiled next to the stack.
  pub new_windows_join_focused_stack: bool,

  /// Where windows added to a stack are placed among its tabs.
  pub new_tab_position: NewTabPosition,

  /// Whether popups opened by an app that has windows in a stack (windows
  /// with an owner window from that app) open as floating windows.
  pub float_owned_popups: bool,
}

impl Default for StackConfig {
  fn default() -> Self {
    let color = |hex: &str| BorderColorSource::Value(hex.to_string());

    Self {
      tab_bar_height: LengthValue::from_px(28),
      tab_bar_position: TabBarPosition::Top,
      tab_bar_background: color("#1f1f1f"),
      tab_active_background: color("#3a3a3a"),
      tab_hover_background: color("#2c2c2c"),
      tab_urgent_background: color("#8a5a00"),
      tab_inactive_background: color("#00000000"),
      tab_text_color: color("#ffffff"),
      tab_inactive_text_color: color("#a0a0a0"),
      tab_font_family: "Segoe UI Variable Text".to_string(),
      tab_font_size: LengthValue::from_px(12),
      tab_corner_radius: LengthValue::from_px(8),
      tab_min_width: LengthValue::from_px(48),
      tab_max_width: LengthValue::from_px(0),
      show_tab_icons: true,
      show_tab_numbers: false,
      tab_close_button: TabCloseButton::Hover,
      tab_title_overrides: Vec::new(),
      auto_stack: Vec::new(),
      new_windows_join_focused_stack: false,
      new_tab_position: NewTabPosition::End,
      float_owned_popups: true,
    }
  }
}

/// When tabs show a close button.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq,
)]
#[serde(rename_all = "snake_case")]
pub enum TabCloseButton {
  /// On the active tab and the hovered tab.
  #[default]
  Hover,
  /// On every tab.
  Always,
  /// Never; tabs are closed with a middle click or the context menu.
  Never,
}

/// A regex replacement applied to window titles shown on tabs.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct TabTitleOverride {
  /// Pattern to replace (Rust `regex` syntax).
  pub regex: String,

  /// Replacement text; `$1` etc. refer to capture groups.
  #[serde(default)]
  pub replace: String,
}

/// A rule that puts matching windows into a named stack when they open.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct AutoStackRuleConfig {
  /// Name of the stack. One stack exists per name, across all workspaces.
  pub name: String,

  /// Windows matching any of these join the stack.
  #[serde(rename = "match")]
  pub match_window: Vec<WindowMatchConfig>,

  /// Windows matching any of these never join the stack.
  #[serde(default)]
  pub exclude: Vec<WindowMatchConfig>,

  /// Workspace to create the stack on when it doesn't exist yet. Defaults
  /// to the workspace the window would otherwise open on.
  #[serde(default)]
  pub workspace: Option<String>,

  /// Whether windows that have an owner window may join. Owned windows
  /// are usually dialogs, so they are skipped by default.
  #[serde(default)]
  pub allow_owned: bool,

  /// Key combinations (e.g. `ctrl+p`) pressed in a window once, after it
  /// opens and joins the stack.
  #[serde(
    default,
    deserialize_with = "deserialize_bindings",
    serialize_with = "serialize_bindings"
  )]
  pub send_keys_on_join: Vec<Keybinding>,

  /// What happens to tabs with the same title as a window joining the
  /// stack.
  #[serde(default)]
  pub duplicates: DuplicateTabs,
}

/// What happens to tabs with the same title as a window joining a stack.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateTabs {
  /// Both are kept.
  #[default]
  Keep,

  /// The older windows are closed.
  CloseOlder,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct BindingModeConfig {
  /// Name of the binding mode.
  pub name: String,

  /// Display name of the binding mode.
  #[serde(default)]
  pub display_name: Option<String>,

  /// Keybindings that will be active when the binding mode is active.
  #[serde(default)]
  pub keybindings: Vec<KeybindingConfig>,
}

/// Settings of the individual layouts.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct LayoutsConfig {
  pub scrolling: ScrollingLayoutConfig,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct ScrollingLayoutConfig {
  /// Width of a new column.
  pub default_column_width: ColumnWidth,

  /// Widths `cycle-column-width` steps through, as percentages of the
  /// workspace or in pixels.
  pub preset_column_widths: Vec<LengthValue>,

  /// Heights `cycle-window-height` steps through, as percentages of the
  /// workspace or in pixels.
  pub preset_window_heights: Vec<LengthValue>,

  /// When focusing a column puts it in the middle of the workspace.
  pub center_focused_column: CenterFocusedColumn,

  /// Whether the only column of a workspace is kept in its middle.
  pub always_center_single_column: bool,

  /// How a column that windows are added to shows them.
  pub default_column_display: ColumnDisplay,

  /// With `general.focus_follows_cursor`, how far the view may scroll to
  /// focus the window under the cursor, as a percentage of the workspace
  /// width. Windows that would scroll it further aren't focused by
  /// hovering. Unset for no limit.
  pub focus_follows_cursor_max_scroll: Option<LengthValue>,

  /// Whether a click on a column that focusing scrolls to (e.g. one
  /// partly off screen) only focuses it, rather than also reaching its
  /// window.
  pub click_to_scroll: bool,

  /// Room kept free at the workspace's sides: columns are fitted between
  /// the struts, so the columns beside them always peek out there.
  pub struts: StrutsConfig,
}

/// Room a scrolling layout keeps free at the sides of its workspace, each
/// a percentage of the workspace width or pixels. Pixels scale with the
/// monitor's DPI as the gaps do.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct StrutsConfig {
  pub left: LengthValue,
  pub right: LengthValue,
}

impl Default for StrutsConfig {
  fn default() -> Self {
    Self {
      left: LengthValue::from_px(0),
      right: LengthValue::from_px(0),
    }
  }
}

/// Width of a new column in a scrolling layout.
#[derive(Clone, Debug, PartialEq)]
pub enum ColumnWidth {
  /// The width its windows have as they join the strip, e.g. the size an
  /// app opened its window at. Written as `"window"`.
  Window,

  /// A percentage of the workspace, or pixels.
  Length(LengthValue),
}

/// Deserializes `"window"`, or a `LengthValue` as a string or a struct.
impl<'de> Deserialize<'de> for ColumnWidth {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>,
  {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ColumnWidthDe {
      String(String),
      Length(LengthValue),
    }

    match ColumnWidthDe::deserialize(deserializer)? {
      ColumnWidthDe::String(str) if str == "window" => Ok(Self::Window),
      ColumnWidthDe::String(str) => LengthValue::from_str(&str)
        .map(Self::Length)
        .map_err(serde::de::Error::custom),
      ColumnWidthDe::Length(length) => Ok(Self::Length(length)),
    }
  }
}

impl Serialize for ColumnWidth {
  fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
  where
    S: Serializer,
  {
    match self {
      Self::Window => serializer.serialize_str("window"),
      Self::Length(length) => length.serialize(serializer),
    }
  }
}

/// When focusing a column of a scrolling layout centers it.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CenterFocusedColumn {
  /// Never: the view scrolls just far enough to show the column whole.
  #[default]
  Never,
  /// The focused column is always in the middle.
  Always,
  /// Only a column that doesn't fit on screen together with the
  /// previously focused one is centered.
  OnOverflow,
}

/// How a column of a scrolling layout shows its windows.
#[derive(
  Clone,
  Copy,
  Debug,
  Default,
  Deserialize,
  PartialEq,
  Eq,
  Serialize,
  clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
pub enum ColumnDisplay {
  /// Stacked one above the other.
  #[default]
  Normal,
  /// As the tabs of a stack, one shown at a time.
  Tabbed,
}

impl ScrollingLayoutConfig {
  /// Whether the view keeps the active column of a strip of `columns` in
  /// its middle, rather than only scrolling to show it.
  #[must_use]
  pub fn keeps_centered(&self, columns: usize) -> bool {
    self.center_focused_column == CenterFocusedColumn::Always
      || (self.always_center_single_column && columns <= 1)
  }
}

impl Default for ScrollingLayoutConfig {
  fn default() -> Self {
    let thirds = || {
      [1. / 3., 0.5, 2. / 3.]
        .into_iter()
        .map(|amount| LengthValue {
          amount,
          unit: LengthUnit::Percentage,
        })
        .collect()
    };

    Self {
      default_column_width: ColumnWidth::Length(LengthValue {
        amount: 0.5,
        unit: LengthUnit::Percentage,
      }),
      preset_column_widths: thirds(),
      preset_window_heights: thirds(),
      center_focused_column: CenterFocusedColumn::default(),
      always_center_single_column: false,
      default_column_display: ColumnDisplay::default(),
      focus_follows_cursor_max_scroll: None,
      click_to_scroll: true,
      struts: StrutsConfig::default(),
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct GapsConfig {
  /// Whether to scale the gaps with the DPI of the monitor.
  pub scale_with_dpi: bool,

  /// Gap between adjacent windows.
  pub inner_gap: LengthValue,

  /// Gap between windows and the screen edge.
  pub outer_gap: RectDelta,

  /// Gap between window and the screen edge if there is only one window
  /// in the workspace
  pub single_window_outer_gap: Option<RectDelta>,
}

impl Default for GapsConfig {
  fn default() -> Self {
    GapsConfig {
      scale_with_dpi: true,
      inner_gap: LengthValue::from_px(0),
      outer_gap: RectDelta::new(
        LengthValue::from_px(0),
        LengthValue::from_px(0),
        LengthValue::from_px(0),
        LengthValue::from_px(0),
      ),
      single_window_outer_gap: None,
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
#[allow(clippy::struct_excessive_bools)]
pub struct GeneralConfig {
  /// Config for automatically moving the cursor.
  pub cursor_jump: CursorJumpConfig,

  /// Config for moving and resizing windows by dragging anywhere on them
  /// with a modifier key held.
  pub grab_and_move: GrabAndMoveConfig,

  /// Whether to automatically focus windows underneath the cursor.
  pub focus_follows_cursor: bool,

  /// Whether to switch back and forth between the previously focused
  /// workspace when focusing the current workspace.
  pub toggle_workspace_on_refocus: bool,

  /// Whether to keep focus where it is when a window on a hidden
  /// workspace forces itself into the foreground.
  ///
  /// The window is marked as urgent instead of being followed, which is
  /// broadcast via the `window_urgency_changed` event.
  pub ignore_focus_steal: bool,

  /// Whether workspaces can be created on-demand beyond the ones declared
  /// in the `workspaces` config.
  ///
  /// Dynamic workspaces are named with the lowest unused positive integer
  /// and are destroyed once they become empty.
  pub dynamic_workspaces: bool,

  /// Layout of workspaces that don't set their own `layout`.
  pub default_layout: Layout,

  /// Commands to run when the WM has started (e.g. to run a script or
  /// launch another application).
  pub startup_commands: Vec<InvokeCommand>,

  /// Commands to run just before the WM is shutdown.
  pub shutdown_commands: Vec<InvokeCommand>,

  /// Commands to run after the WM config has reloaded.
  pub config_reload_commands: Vec<InvokeCommand>,

  /// Affects which windows get shown in the native Windows taskbar.
  pub show_all_in_taskbar: bool,
}

impl Default for GeneralConfig {
  fn default() -> Self {
    GeneralConfig {
      cursor_jump: CursorJumpConfig::default(),
      grab_and_move: GrabAndMoveConfig::default(),
      focus_follows_cursor: false,
      toggle_workspace_on_refocus: true,
      dynamic_workspaces: false,
      default_layout: Layout::Split,
      ignore_focus_steal: false,
      startup_commands: vec![],
      shutdown_commands: vec![],
      config_reload_commands: vec![],
      show_all_in_taskbar: false,
    }
  }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct GrabAndMoveConfig {
  /// Whether holding `modifier` and dragging a managed window with the
  /// left mouse button moves it, as a drag by its title bar does.
  pub enabled: bool,

  /// Key to hold for a press to grab the window under the cursor.
  pub modifier: GrabModifier,

  /// Whether dragging with the right mouse button resizes the window from
  /// its edges nearest to the press. Off, right clicks reach the window.
  pub resize: bool,

  /// How a resize draws the windows it changes.
  pub draw: GrabDraw,
}

impl Default for GrabAndMoveConfig {
  fn default() -> Self {
    Self {
      enabled: true,
      modifier: GrabModifier::Alt,
      resize: true,
      draw: GrabDraw::Live,
    }
  }
}

/// How a grab resize draws the windows it changes.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq,
)]
#[serde(rename_all = "snake_case")]
pub enum GrabDraw {
  /// The real windows, each drawn at its new size as soon as its app has
  /// applied it.
  #[default]
  Live,
  /// Stand-ins of the windows and their borders, drawn at the layout's
  /// rects together on every frame, while the real windows, hidden, are
  /// resized behind them. Tiled windows outside stacks only; others are
  /// drawn live.
  Peeks,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct CursorJumpConfig {
  /// Whether to automatically move the cursor on the specified trigger.
  pub enabled: bool,

  /// Trigger for cursor jump.
  pub trigger: CursorJumpTrigger,

  /// Whether switching workspaces jumps too. Off keeps the cursor where
  /// it is, e.g. on a status bar's workspace button just clicked.
  pub on_workspace_switch: bool,
}

impl Default for CursorJumpConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      trigger: CursorJumpTrigger::default(),
      on_workspace_switch: true,
    }
  }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorJumpTrigger {
  #[default]
  MonitorFocus,
  WindowFocus,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct KeybindingConfig {
  /// Keyboard shortcut to trigger the keybinding.
  #[serde(
    deserialize_with = "deserialize_bindings",
    serialize_with = "serialize_bindings"
  )]
  pub bindings: Vec<Keybinding>,

  /// WM commands to run when the keybinding is triggered.
  pub commands: Vec<InvokeCommand>,

  /// How long after it triggers it can't trigger again, e.g. to step once
  /// per flick of a mouse wheel.
  #[serde(default)]
  pub cooldown_ms: Option<u32>,
}

/// The window overview opened by `toggle-overview`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewConfig {
  /// Which overview opens: the classic one, or v2 while it is built.
  pub engine: OverviewEngine,

  /// Name of the layout `toggle-overview` opens on, unless it names one.
  pub layout: String,

  /// The layouts, by name, in the order `Tab` goes through them.
  pub layouts: OverviewLayouts,

  /// Whether the search field shows along the bottom; without it, typing
  /// still searches, and `F1` still shows the shortcuts.
  pub search_hint: bool,

  /// Opening the overview by resting the cursor in a corner.
  pub hot_corner: OverviewHotCornerConfig,

  /// Corners, font, colors and the window highlight.
  pub look: OverviewLookConfig,

  /// What shows behind the cards.
  pub wallpaper: OverviewWallpaperConfig,

  /// Opening, closing and moving between selections and layouts.
  pub animation: OverviewAnimationConfig,

  /// Flourishes, all off by default but the picked window growing a
  /// little. The sample config sets only the lift, dim and stagger.
  pub effects: OverviewEffects,

  /// Overview v2's own settings, used while `engine` is `v2`.
  pub v2: OverviewV2Style,
}

/// Which overview `toggle-overview` opens.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewEngine {
  /// The overview built on DWM thumbnails, with every layout.
  #[default]
  Classic,

  /// The overview rebuilt on live captures, every motion run by the
  /// compositor. Being built: see `docs/agents/plans/overview-v2.md`.
  V2,
}

impl Default for OverviewConfig {
  fn default() -> Self {
    Self {
      engine: OverviewEngine::default(),
      layout: "expose".to_string(),
      layouts: OverviewLayouts::default(),
      search_hint: false,
      hot_corner: OverviewHotCornerConfig::default(),
      look: OverviewLookConfig::default(),
      wallpaper: OverviewWallpaperConfig::default(),
      animation: OverviewAnimationConfig::default(),
      effects: OverviewEffects::default(),
      v2: OverviewV2Style::default(),
    }
  }
}

impl OverviewConfig {
  /// The layout named `name`, or `layout` without one.
  #[must_use]
  pub fn layout_mode(
    &self,
    name: Option<&str>,
  ) -> Option<OverviewLayoutMode> {
    let name = name.unwrap_or(&self.layout);
    self
      .layouts
      .0
      .iter()
      .position(|named| named.name == name)
      .map(|index| {
        OverviewLayoutMode::new(index, self.layouts.0[index].layout)
      })
  }

  /// Why the overview's settings can't be used, if they can't: no
  /// layouts, or `layout` naming none.
  #[must_use]
  pub fn problem(&self) -> Option<String> {
    if self.layouts.0.is_empty() {
      return Some("`overview.layouts` has no layouts.".to_string());
    }
    if self.layout_mode(None).is_none() {
      let names = self
        .layouts
        .0
        .iter()
        .map(|named| named.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
      return Some(format!(
        "`overview.layout` is '{}', but `overview.layouts` only has: {names}.",
        self.layout
      ));
    }
    None
  }
}

/// The overview's layouts, written as a map from name to settings, kept
/// in the order written.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewLayouts(pub Vec<OverviewNamedLayout>);

impl Default for OverviewLayouts {
  fn default() -> Self {
    Self(OverviewNamedLayout::defaults())
  }
}

impl<'de> Deserialize<'de> for OverviewLayouts {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>,
  {
    struct LayoutsVisitor;

    impl<'de> serde::de::Visitor<'de> for LayoutsVisitor {
      type Value = OverviewLayouts;

      fn expecting(
        &self,
        formatter: &mut std::fmt::Formatter,
      ) -> std::fmt::Result {
        formatter.write_str("a map of layout names to their settings")
      }

      fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
      where
        A: serde::de::MapAccess<'de>,
      {
        let mut layouts = Vec::<OverviewNamedLayout>::new();
        while let Some(name) = map.next_key::<String>()? {
          // `null` for a layout of only defaults, e.g. `grid:`.
          let layout = map
            .next_value::<Option<OverviewLayout>>()?
            .unwrap_or_default();
          if layouts.iter().any(|named| named.name == name) {
            return Err(serde::de::Error::custom(format!(
              "overview layout '{name}' is given twice"
            )));
          }
          layouts.push(OverviewNamedLayout { name, layout });
        }
        Ok(OverviewLayouts(layouts))
      }
    }

    deserializer.deserialize_map(LayoutsVisitor)
  }
}

impl Serialize for OverviewLayouts {
  fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
  where
    S: Serializer,
  {
    use serde::ser::SerializeMap;

    let mut map = serializer.serialize_map(Some(self.0.len()))?;
    for named in &self.0 {
      map.serialize_entry(&named.name, &named.layout)?;
    }
    map.end()
  }
}

/// Opening the overview by resting the cursor in a corner of a monitor.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewHotCornerConfig {
  /// Corner that opens the overview as the cursor rests in it, as
  /// `toggle-overview` does.
  pub corner: HotCorner,

  /// How long the cursor rests in the corner before it opens the
  /// overview; `0` opens it at once.
  pub delay_ms: u32,
}

impl Default for OverviewHotCornerConfig {
  fn default() -> Self {
    Self {
      corner: HotCorner::default(),
      delay_ms: 300,
    }
  }
}

/// How the overview's cards, text and highlights look.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewLookConfig {
  /// Corner radius of the cards and the framed wallpaper's panel, in
  /// logical pixels, which the windows on them are rounded by too, at
  /// most their own few pixels: `0` for square ones.
  pub corner_radius: f32,

  /// Font of the overview's text; Segoe UI when it isn't installed.
  pub font_family: String,

  pub colors: OverviewColorsConfig,

  /// How the selected or hovered window is marked.
  pub window_highlight: OverviewWindowHighlight,
}

impl Default for OverviewLookConfig {
  fn default() -> Self {
    Self {
      corner_radius: 14.0,
      font_family: "Segoe UI Variable Text".to_string(),
      colors: OverviewColorsConfig::default(),
      window_highlight: OverviewWindowHighlight::default(),
    }
  }
}

/// The wallpaper behind the overview's cards.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewWallpaperConfig {
  /// The sharp wallpaper framed on a panel, or the blurred wallpaper.
  pub style: OverviewWallpaperStyle,

  /// Around the framed panel, given like a border's color (see
  /// [`BorderColorSource`]), e.g. `"accent"` for the OS accent color.
  pub color: BorderColorSource,

  /// Wallpaper showing around the shown workspace's windows on the
  /// framed panel, in logical pixels.
  pub padding: f32,

  /// Whether the framed panel casts a soft shadow.
  pub shadow: bool,

  /// Blur radius of the blurred wallpaper.
  pub blur: f32,

  /// Tint over the blurred wallpaper; its alpha is how dark it gets.
  pub tint: Color,
}

impl Default for OverviewWallpaperConfig {
  fn default() -> Self {
    Self {
      style: OverviewWallpaperStyle::default(),
      color: BorderColorSource::Value("#141416ff".to_string()),
      padding: 16.0,
      shadow: true,
      blur: 40.0,
      tint: rgba(0x0000_0066),
    }
  }
}

/// Colors of the overview.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewColorsConfig {
  /// Selection and highlights, given like a border's color (see
  /// [`BorderColorSource`]). The focused window's border color when
  /// `None`.
  pub accent: Option<BorderColorSource>,

  /// Background of a workspace card.
  pub card: Color,

  /// Background of a hovered card, and of a window without a preview.
  pub surface: Color,

  /// Strip a window's title sits on.
  pub caption: Color,

  pub text: Color,

  /// Secondary text, e.g. the search's hit count.
  pub subtext: Color,

  /// What matched, in the search box's list.
  pub search: Color,
}

impl Default for OverviewColorsConfig {
  fn default() -> Self {
    Self {
      accent: None,
      card: rgba(0x1c1c_20e6),
      surface: rgba(0x2a2a_30ff),
      caption: rgba(0x1414_18c7),
      text: rgba(0xf2f2_f5ff),
      subtext: rgba(0xb4b4_bcff),
      search: rgba(0x89b4_faff),
    }
  }
}

/// How the overview animates.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewAnimationConfig {
  /// How the overview opens and closes.
  pub style: OverviewZoomStyle,

  /// Pace of the open and close, written as an animation's `easing`. A
  /// spring takes as long as it needs to settle, whatever the durations.
  pub easing: EasingFunction,

  /// Pace of the open alone; unset opens at `easing`'s.
  pub open_easing: Option<EasingFunction>,

  /// Length of the open; `0` opens it instantly.
  pub open_ms: u32,

  /// Length of the close, into the picked workspace; `0` closes it
  /// instantly.
  pub close_ms: u32,

  /// How the activities change the workspace they show large.
  pub switch: OverviewSwitchStyle,

  /// About how long cards and windows take to move to a new selection or
  /// layout, e.g. the shown workspace sliding over to the next; `0` moves
  /// them at once.
  pub switch_ms: u32,

  /// How long the selection and hover highlights take to settle onto
  /// what they mark next and to fade in or out, as the shortcut sheet
  /// does; `0` snaps them.
  pub highlight_ms: u32,

  /// Pace of what a search moves as its query changes (windows spreading,
  /// growing and fading, cards dimming), written as an animation's
  /// `easing`; unset moves it as a switch does, overshooting by `bounce`.
  /// A spring takes as long as it needs to settle, whatever `search_ms`.
  pub search_easing: Option<EasingFunction>,

  /// Length of what a search moves; unset takes `switch_ms`. `0` moves it
  /// at once.
  pub search_ms: Option<u32>,

  /// How far cards and windows overshoot where they head before settling
  /// back, from `0` (not at all) to `0.8` (wobbly).
  pub bounce: f32,

  /// Openness from which names and highlights start to show, from `0` to
  /// `0.95`.
  pub chrome_from: f32,
}

impl OverviewAnimationConfig {
  /// Pace of the open.
  #[must_use]
  pub fn open_easing(&self) -> &EasingFunction {
    self.open_easing.as_ref().unwrap_or(&self.easing)
  }

  /// Length of what a search moves.
  #[must_use]
  pub fn search_ms(&self) -> u32 {
    self.search_ms.unwrap_or(self.switch_ms)
  }

  /// `chrome_from`, within 0 to 0.95.
  #[must_use]
  pub fn clamped_chrome_from(&self) -> f32 {
    if self.chrome_from.is_finite() {
      self.chrome_from.clamp(0.0, 0.95)
    } else {
      Self::default().chrome_from
    }
  }
}

impl Default for OverviewAnimationConfig {
  fn default() -> Self {
    Self {
      style: OverviewZoomStyle::default(),
      // Stiffer than other animations' springs, so the zoom moves on its
      // first frame rather than seeming to start late.
      easing: EasingFunction::Spring(SpringParams {
        stiffness: 1200.,
        ..SpringParams::default()
      }),
      open_easing: Some(EasingFunction::Spring(SpringParams {
        stiffness: 1400.,
        ..SpringParams::default()
      })),
      open_ms: 280,
      close_ms: 220,
      switch: OverviewSwitchStyle::default(),
      switch_ms: 260,
      highlight_ms: 140,
      search_easing: None,
      search_ms: None,
      bounce: 0.0,
      chrome_from: 0.3,
    }
  }
}

/// A color written as `0xRRGGBBAA`, as in the config.
const fn rgba(hex: u32) -> Color {
  let [r, g, b, a] = hex.to_be_bytes();
  Color { r, g, b, a }
}

/// Corner of a monitor that opens the overview.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum HotCorner {
  /// No corner opens it.
  #[default]
  None,
  TopLeft,
  TopRight,
  BottomLeft,
  BottomRight,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowBehaviorConfig {
  /// New windows are created in this state whenever possible.
  pub initial_state: InitialWindowState,

  /// Sets the default options for when a new window is created. This also
  /// changes the defaults for when the state change commands, like
  /// `set_floating`, are used without any flags.
  pub state_defaults: WindowStateDefaultsConfig,

  /// Whether a new window on a workspace takes any fullscreen window on
  /// that workspace back out of fullscreen.
  ///
  /// A fullscreen window covers the entire workspace, so without this a
  /// newly spawned window opens hidden behind it. Matches Hyprland, which
  /// drops fullscreen as soon as another window joins the workspace.
  pub exit_fullscreen_on_new_window: bool,

  /// Highlight of where a dragged window will land.
  pub drop_indicator: DropIndicatorConfig,
}

impl Default for WindowBehaviorConfig {
  fn default() -> Self {
    WindowBehaviorConfig {
      initial_state: InitialWindowState::default(),
      state_defaults: WindowStateDefaultsConfig::default(),
      exit_fullscreen_on_new_window: true,
      drop_indicator: DropIndicatorConfig::default(),
    }
  }
}

/// Highlight shown while dragging a window, over where it will land if
/// dropped: the half of the window it goes beside, or the stack it joins.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct DropIndicatorConfig {
  pub enabled: bool,

  /// Given like a border's color (see [`BorderColorSource`]). The focused
  /// window's border color when `None`.
  pub color: Option<BorderColorSource>,
}

impl Default for DropIndicatorConfig {
  fn default() -> Self {
    DropIndicatorConfig {
      enabled: true,
      color: None,
    }
  }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InitialWindowState {
  #[default]
  Tiling,
  Floating,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowStateDefaultsConfig {
  pub floating: FloatingStateConfig,
  pub fullscreen: FullscreenStateConfig,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FloatingStateConfig {
  /// Whether to center new floating windows.
  pub centered: bool,

  /// Whether to show floating windows as always on top.
  pub shown_on_top: bool,
}

impl Default for FloatingStateConfig {
  fn default() -> Self {
    FloatingStateConfig {
      centered: true,
      // Defaults on because tiling windows fill the workspace: the z-order
      // pass raises whichever state group the focused window belongs to,
      // so focusing a tiling window otherwise buries every floating
      // one behind a full-screen-width tile with no way to see it.
      // Still an option -- set `false` to get the old behaviour
      // back.
      shown_on_top: true,
    }
  }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FullscreenStateConfig {
  /// Whether to prefer fullscreen windows to be maximized.
  pub maximized: bool,

  /// Whether to show fullscreen windows as always on top.
  pub shown_on_top: bool,
}

impl Default for FullscreenStateConfig {
  fn default() -> Self {
    FullscreenStateConfig {
      maximized: true,
      shown_on_top: false,
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowEffectsConfig {
  /// Visual effects to apply to the focused window.
  pub focused_window: WindowEffectConfig,

  /// Visual effects to apply to non-focused windows.
  pub other_windows: WindowEffectConfig,

  /// Visual effects to apply to windows that requested attention, until
  /// they are focused. Unset, they take `other_windows`' effects.
  pub urgent_window: Option<WindowEffectConfig>,

  /// Whether to drop the border effect while a window is fullscreen.
  ///
  /// A fullscreen window has nothing beside it to be delimited from, so
  /// the ring reads as an inset frame around the screen -- and on a
  /// monitor-sized window it is drawn over content rather than beside
  /// it.
  pub hide_border_on_fullscreen: bool,

  /// Whether tiling windows are shrunk by the widest border so their
  /// rings fit within the tiling layout, rather than reaching past it
  /// over neighbors and off the monitor.
  pub reserve_border_space: bool,
}

impl Default for WindowEffectsConfig {
  fn default() -> Self {
    WindowEffectsConfig {
      focused_window: WindowEffectConfig::default(),
      other_windows: WindowEffectConfig::default(),
      urgent_window: None,
      hide_border_on_fullscreen: false,
      reserve_border_space: true,
    }
  }
}

/// Which of the `window_effects` sets a window takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectSet {
  Focused,
  Urgent,
  Other,
}

impl EffectSet {
  /// The set of a window that is focused or not, and urgent or not. A
  /// focused window is never urgent.
  #[must_use]
  pub fn of(is_focused: bool, is_urgent: bool) -> Self {
    match (is_focused, is_urgent) {
      (true, _) => Self::Focused,
      (false, true) => Self::Urgent,
      (false, false) => Self::Other,
    }
  }
}

impl WindowEffectsConfig {
  /// The effects for a window taking `set`.
  #[must_use]
  pub fn for_set(&self, set: EffectSet) -> &WindowEffectConfig {
    match set {
      EffectSet::Focused => &self.focused_window,
      EffectSet::Urgent => {
        self.urgent_window.as_ref().unwrap_or(&self.other_windows)
      }
      EffectSet::Other => &self.other_windows,
    }
  }

  /// Whether any set has `effect` on.
  #[must_use]
  pub fn any(&self, effect: impl Fn(&WindowEffectConfig) -> bool) -> bool {
    [&self.focused_window, &self.other_windows]
      .into_iter()
      .chain(&self.urgent_window)
      .any(effect)
  }

  /// How far a window's border overlay may reach past it, whichever sets
  /// with a border on it takes or blends between, or `0.0` with none (see
  /// `BorderOverlayParams::reserve`): the widest border plus the farthest
  /// glow, as a blend lerps the width while drawing the farther glow.
  #[must_use]
  pub fn border_reserve(&self, gaps: &GapsConfig) -> f32 {
    let inset = self.border_inset();
    let (width, reach) = [&self.focused_window, &self.other_windows]
      .into_iter()
      .chain(&self.urgent_window)
      .filter_map(|set| set.border.reaches(inset, gaps))
      .fold((0.0, 0.0), |(width, reach): (f32, f32), (w, r)| {
        (width.max(w), reach.max(r))
      });

    (width + reach).ceil()
  }

  /// How far tiling windows are inset from their layout rect to make room
  /// for their border: the widest border of any set, or `0` with
  /// `reserve_border_space` off or no border on.
  ///
  /// The widest rather than the window's own, so a focus change doesn't
  /// resize the windows whose style it changes.
  #[must_use]
  pub fn border_inset(&self) -> i32 {
    if !self.reserve_border_space {
      return 0;
    }

    [&self.focused_window, &self.other_windows]
      .into_iter()
      .chain(&self.urgent_window)
      .filter(|set| set.border.enabled)
      .map(|set| set.border.width.to_px(0, None).max(0))
      .max()
      .unwrap_or(0)
  }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowEffectConfig {
  /// Config for optionally applying a colored border.
  pub border: BorderEffectConfig,

  /// Config for optionally hiding the title bar.
  pub hide_title_bar: HideTitleBarEffectConfig,

  /// Config for optionally changing the corner style.
  pub corner_style: CornerEffectConfig,

  /// Config for optionally applying transparency.
  pub transparency: TransparencyEffectConfig,

  /// Config for optionally applying a DWM backdrop material.
  #[serde(alias = "blur_behind")]
  pub backdrop: BackdropEffectConfig,

  /// Single knob for how round this window's corners are.
  ///
  /// Drives the window's own corners *and* every overlay drawn around it,
  /// so the two always agree.
  ///
  /// The overlays follow this value exactly. The window itself can only
  /// take the three presets Windows exposes through
  /// `DWMWA_WINDOW_CORNER_PREFERENCE`, so it snaps to the nearest one:
  /// `0` gives square, up to [`CornerStyle::SmallRounded`]'s radius
  /// gives small rounded, anything above gives rounded. A radius past
  /// roughly 8px (at 100% scaling) therefore rounds the ring further than
  /// the window can follow -- an OS limit, not a config one.
  ///
  /// When unset, falls back to the `corner_style` block. `border.radius`
  /// still overrides the ring on top of either.
  pub corner_radius: Option<LengthValue>,
}

impl WindowEffectConfig {
  /// The corner preference to hand the real window, on a monitor whose
  /// DPI scale is `dpi_scale`.
  ///
  /// `corner_radius` wins when set, snapped to the nearest preset at that
  /// scale; otherwise the `corner_style` block decides, and `Default`
  /// means "leave whatever the app asked for alone".
  #[must_use]
  pub fn resolved_corner_style(&self, dpi_scale: f32) -> CornerStyle {
    match &self.corner_radius {
      Some(radius) => {
        #[allow(clippy::cast_precision_loss)]
        let px = radius.to_px(0, None) as f32;

        if px <= 0.0 {
          CornerStyle::Square
        } else if px <= CornerStyle::SmallRounded.radius_px(dpi_scale) {
          CornerStyle::SmallRounded
        } else {
          CornerStyle::Rounded
        }
      }
      None if self.corner_style.enabled => self.corner_style.style,
      None => CornerStyle::Default,
    }
  }

  /// Radius, in physical px, that overlays should treat the window's
  /// corners as having on a monitor whose DPI scale is `dpi_scale`, so
  /// they sit concentric with it.
  ///
  /// Follows `corner_radius` exactly when set -- deliberately *not* the
  /// snapped preset's radius, so a ring can be rounder than the three
  /// presets allow (which is the point of accepting a free-form radius
  /// at all). A preset's radius is scaled, as Windows scales it.
  #[must_use]
  pub fn window_corner_radius_px(&self, dpi_scale: f32) -> f32 {
    match &self.corner_radius {
      #[allow(clippy::cast_precision_loss)]
      Some(radius) => radius.to_px(0, None) as f32,
      None => self.resolved_corner_style(dpi_scale).radius_px(dpi_scale),
    }
  }
}

/// Backdrop rendered behind a window: a crop of the desktop wallpaper,
/// blurred once per monitor into an opaque image.
///
/// In a tiling layout nothing sits behind a tiled window except the
/// wallpaper, so the image never changes and is computed once rather than
/// per frame. Being opaque, it also lets DWM skip compositing what is
/// behind the overlay rather than blending it every frame.
///
/// Drawn by a persistent overlay window behind the managed window, never
/// applied to the window itself: SWCA on a window the `transparency`
/// effect has made `WS_EX_LAYERED` conflicts, and DWM's own materials only
/// paint where an application leaves its surface unpainted, which nearly
/// none do.
///
/// The overlay's own corner radius is deliberately not configurable here:
/// it is derived from `corner_style` (see `CornerStyle::radius_px`)
/// so it always matches the real managed window's rendered corners instead
/// of risking a visual mismatch.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct BackdropEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// RGBA tint blended over the blurred backdrop.
  ///
  /// Accepts `#RRGGBB` (fully opaque) or `#RRGGBBAA`. When `None`, a
  /// near-transparent black (`alpha = 1`) is used.
  pub tint: Option<Color>,

  /// Blur radius/intensity.
  ///
  /// Baked into the per-monitor image rather than evaluated per frame, so
  /// changing it re-renders that image once and costs nothing thereafter.
  pub blur_amount: f32,

  /// Opacity of the backdrop overlay's own composited visual (blur and
  /// tint together, as one unit), from `0.0` to `1.0`.
  ///
  /// Distinct from `tint`'s own alpha channel: `tint`'s alpha only blends
  /// the flat tint layer over the blur layer beneath it, while this
  /// scales the *entire* overlay -- unrelated to the real managed
  /// window's own `transparency` effect, which fades the window itself
  /// via `SetLayeredWindowAttributes`, not the overlay.
  pub opacity: f32,

  /// Saturation of the blurred backdrop, from `0.0` (grayscale) to `2.0`
  /// (oversaturated); `1.0` leaves it unchanged. Values outside that
  /// range aren't clamped -- D2D1's `Saturation` effect accepts them but
  /// the result is undefined/implementation-specific.
  pub saturation: f32,

  /// Exposure adjustment in stops; `0.0` is unchanged, negative darkens.
  pub exposure: f32,

  /// Contrast adjustment from `-1.0` to `1.0`; `0.0` is unchanged.
  pub contrast: f32,

  /// Highlight recovery from `-1.0` to `1.0`; `0.0` is unchanged,
  /// negative pulls bright areas down.
  ///
  /// Tone-selective where `exposure` is not: it touches only the bright
  /// end, so a blown-out sky can be brought down without dragging the
  /// whole image toward black. The right knob for making text readable.
  pub highlights: f32,

  /// Shadow lift from `-1.0` to `1.0`; `0.0` is unchanged, positive opens
  /// dark areas up.
  pub shadows: f32,

  /// Strength of a darkening gradient toward each window's own edges,
  /// from `0.0` (off) to `1.0`.
  ///
  /// The only one of these knobs that is not baked: it is a gradient
  /// visual measured from the window's rect. Baking it would anchor the
  /// falloff to the monitor instead, since one image is shared by every
  /// window on it.
  ///
  /// The right knob for toning a bright backdrop down behind text -- it
  /// leaves the overlay opaque, where `opacity` would make it translucent
  /// again and undo the backdrop's whole reason for being.
  pub vignette: f32,

  /// Opacity of a monochrome noise layer over the blurred image, from
  /// `0.0` (off) to `1.0`.
  ///
  /// A fine dither is what makes a blurred image read as frosted glass
  /// rather than an out-of-focus photo.
  pub grain: f32,

  /// How much the backdrop follows the window across its monitor. `1.0`
  /// pins the image to the desktop; lower values let it drift against the
  /// window as it moves, which reads as depth.
  ///
  /// Not baked -- it selects a different part of an already-rendered
  /// image, so any value costs the same (nothing).
  pub parallax: f32,
}

impl Default for BackdropEffectConfig {
  fn default() -> Self {
    Self {
      enabled: false,
      tint: None,
      blur_amount: 30.0,
      opacity: 1.0,
      saturation: 1.0,
      exposure: 0.0,
      contrast: 0.0,
      highlights: 0.0,
      shadows: 0.0,
      vignette: 0.0,
      grain: 0.0,
      parallax: 1.0,
    }
  }
}

impl BackdropEffectConfig {
  /// Returns the tint for the backdrop overlay.
  ///
  /// Doubles as the "does this window get a `NativeBackdropOverlay`?"
  /// predicate for every overlay call site, so it returns `None` only when
  /// the effect is disabled -- every remaining style is drawn by an
  /// overlay. When no tint is set, falls back to near-transparent black
  /// (`alpha = 1`) to avoid the solid-fill rendering bug present on some
  /// Windows 10 builds.
  #[must_use]
  pub fn overlay_tint(&self) -> Option<Color> {
    if !self.enabled {
      return None;
    }

    Some(self.tint.unwrap_or(Color {
      r: 0,
      g: 0,
      b: 0,
      a: 1,
    }))
  }

  /// Builds a [`BackdropOverlayParams`] from this config, given the
  /// already-resolved `tint` (see `overlay_tint`) and `corner_radius`
  /// (derived from the sibling `corner_style` effect, not stored on this
  /// struct -- see the trailing comment on this struct's definition).
  ///
  /// Consolidates the field list every `BackdropOverlayParams` call site
  /// would otherwise hand-write, so adding a new overlay knob only touches
  /// this method and the config struct itself, not every call site.
  #[must_use]
  pub fn to_overlay_params(
    &self,
    tint: Color,
    corner_radius: f32,
  ) -> BackdropOverlayParams {
    BackdropOverlayParams {
      tint,
      blur_amount: self.blur_amount,
      corner_radius,
      opacity: self.opacity,
      saturation: self.saturation,
      exposure: self.exposure,
      contrast: self.contrast,
      highlights: self.highlights,
      shadows: self.shadows,
      vignette: self.vignette,
      grain: self.grain,
      parallax: self.parallax,
    }
  }
}

/// Default/fallback border color: used both as [`BorderColorSource`]'s
/// default and when a dynamic source (`"accent"` or `file`) fails to
/// resolve.
const DEFAULT_BORDER_COLOR: Color = Color {
  r: 140,
  g: 190,
  b: 255,
  a: 255,
};

/// Where a border's color comes from.
///
/// Re-resolved every time the border's target color is needed (on focus
/// change, or on a config reload), so a dynamic source tracks its live
/// value with no restart needed.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum BorderColorSource {
  /// A static hex color (`"#rrggbb"`/`"#rrggbbaa"`), or the literal
  /// `"accent"` for the OS's live accent/colorization color.
  Value(String),

  /// Reads a named CSS custom property (`--key: #hex;` or
  /// `--key: rgb(r, g, b);`) from an external generated palette file --
  /// e.g. matugen, pywal, or YASB's `yasb_colors.css`.
  File {
    /// Path to the palette file.
    file: std::path::PathBuf,
    /// The CSS custom property's name, including its leading `--`.
    key: String,
  },
}

impl Default for BorderColorSource {
  fn default() -> Self {
    Self::Value("#8cbeff".to_string())
  }
}

impl BorderColorSource {
  /// Resolves this source to a concrete [`Color`].
  ///
  /// Falls back to [`DEFAULT_BORDER_COLOR`] (logging a warning) if
  /// resolution fails -- an unreadable file, a missing key, an
  /// unrecognized value, an unparseable static hex string, or an OS
  /// accent-color read failure (e.g. on an OS version predating the
  /// `DwmGetColorizationColor` API).
  #[must_use]
  pub fn resolve(&self) -> Color {
    let result: wm_platform::Result<Color> = match self {
      Self::Value(value) if value.eq_ignore_ascii_case("accent") => {
        wm_platform::system_accent_color()
      }
      Self::Value(value) => value.parse::<Color>().map_err(Into::into),
      Self::File { file, key } => wm_platform::color_from_file(file, key),
    };

    result.unwrap_or_else(|err| {
      tracing::warn!(
        "Failed to resolve border color ({err}), falling back to a \
         default color."
      );
      DEFAULT_BORDER_COLOR
    })
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct BorderEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// Color of the window border: a static hex string, the literal
  /// `"accent"` for the OS's live accent/colorization color, or a
  /// `{ file, key }` mapping to read a named CSS custom property from an
  /// external generated palette file (matugen, pywal, YASB, etc.). See
  /// [`BorderColorSource`].
  pub color: BorderColorSource,

  /// Thickness of the window border.
  pub width: LengthValue,

  /// How far the border also reaches in under the window's edge, past
  /// `width`. Hidden behind an opaque edge, it fills in the edge pixel
  /// that see-through windows (Mica, acrylic) leave, which would
  /// otherwise show the wallpaper between window and border.
  pub overlap: LengthValue,

  /// Corner radius of the border ring's outer edge. When `None` (the
  /// default), it's derived from the sibling `corner_style` effect's
  /// radius plus `width`, so the ring lines up concentrically with the
  /// real window's own corners. Set explicitly to use a different radius
  /// than that approximation -- e.g. a larger, more rounded look than
  /// `corner_style`'s fixed presets (`square`/`small_rounded`/`rounded`)
  /// allow.
  pub radius: Option<LengthValue>,

  /// How far the border lightens toward white at its top edge, fading out
  /// down its sides, from `0.0` (off) to `1.0`.
  pub highlight: f32,

  /// Brightness of a hairline along the border's inner edge, like the
  /// edge of a pane of glass, from `0.0` (off) to `1.0`.
  pub rim: f32,

  /// A soft glow of the border's color around it.
  pub glow: BorderGlowConfig,
}

impl Default for BorderEffectConfig {
  fn default() -> Self {
    BorderEffectConfig {
      enabled: false,
      color: BorderColorSource::default(),
      width: LengthValue::from_px(2),
      overlap: LengthValue::from_px(1),
      radius: None,
      highlight: 0.0,
      rim: 0.0,
      glow: BorderGlowConfig::default(),
    }
  }
}

/// A soft glow of a window border's color around it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct BorderGlowConfig {
  /// Whether to enable the glow.
  pub enabled: bool,

  /// How far the glow reaches past the border, at most (see
  /// [`to_border_glow`](Self::to_border_glow)).
  pub reach: LengthValue,

  /// Opacity of the glow against the border, from `0.0` to `1.0`, fading
  /// out from there.
  pub opacity: f32,
}

impl Default for BorderGlowConfig {
  fn default() -> Self {
    BorderGlowConfig {
      enabled: false,
      reach: LengthValue::from_px(10),
      opacity: 0.5,
    }
  }
}

impl BorderGlowConfig {
  /// The glow around a border `border_width` wide, reaching no further
  /// than keeps the inner gap's far side, a neighbor and its border, clear
  /// of it: a glow over a window takes that window's edge from apps that
  /// look up the window under the cursor.
  ///
  /// `border_inset` (see `WindowEffectsConfig::border_inset`) widens the
  /// room by the space it reserves on both windows' sides of the gap, and
  /// is the widest a neighbor's border can be. Without it, a neighbor's
  /// border is taken to be as wide as this one.
  ///
  /// The gap is taken unscaled, which DPI scaling only widens, and as
  /// none when given in percent, which depends on the monitor.
  #[must_use]
  pub fn to_border_glow(
    &self,
    border_width: f32,
    border_inset: i32,
    gaps: &GapsConfig,
  ) -> BorderGlow {
    if !self.enabled {
      return BorderGlow::default();
    }

    #[allow(clippy::cast_precision_loss)]
    let (reach, gap) = (
      self.reach.to_px(0, None) as f32,
      gaps.inner_gap.to_px(0, None) as f32,
    );
    let border_width = border_width.max(0.0);
    #[allow(clippy::cast_precision_loss)]
    let (inset, neighbor_width) = if border_inset > 0 {
      (border_inset as f32, border_inset as f32)
    } else {
      (0.0, border_width)
    };
    let room = gap - border_width - neighbor_width + 2.0 * inset;

    BorderGlow {
      reach: reach.min(room).max(0.0).floor(),
      opacity: self.opacity.clamp(0.0, 1.0),
    }
  }
}

impl BorderEffectConfig {
  /// Border color, or `None` when the border effect is disabled.
  ///
  /// See [`BorderColorSource::resolve`] for how `color` is resolved,
  /// including its fallback behavior on a failed dynamic read.
  #[must_use]
  pub fn abgr_color(&self) -> Option<Color> {
    if !self.enabled {
      return None;
    }

    Some(self.color.resolve())
  }

  /// Builds a [`BorderOverlayParams`] from this config, given the
  /// already-resolved `color` (see [`abgr_color`]), the tracked window's
  /// *own* corner radius (derived from the sibling `corner_style` effect,
  /// not stored on this type), and the `border_inset` and `gaps` the glow
  /// is kept within.
  ///
  /// The overlay's own outer corner radius is `self.radius` when set,
  /// otherwise `window_corner_radius + width` so the ring lines up
  /// concentrically with the real window's own corners by default.
  ///
  /// [`abgr_color`]: BorderEffectConfig::abgr_color
  #[must_use]
  pub fn to_overlay_params(
    &self,
    color: Color,
    window_corner_radius: f32,
    border_inset: i32,
    gaps: &GapsConfig,
  ) -> BorderOverlayParams {
    #[allow(clippy::cast_precision_loss)]
    let width = self.width.to_px(0, None) as f32;

    #[allow(clippy::cast_precision_loss)]
    let corner_radius = self
      .radius
      .as_ref()
      .map_or(window_corner_radius + width, |r| r.to_px(0, None) as f32);

    #[allow(clippy::cast_precision_loss)]
    let overlap = self.overlap.to_px(0, None).max(0) as f32;

    BorderOverlayParams {
      color,
      width,
      overlap,
      corner_radius,
      opacity: 1.0,
      highlight: self.highlight.clamp(0.0, 1.0),
      rim: self.rim.clamp(0.0, 1.0),
      glow: self.glow.to_border_glow(width, border_inset, gaps),
      reserve: 0.0,
    }
  }

  /// The ring's width and its glow's reach past it, as
  /// [`to_overlay_params`](Self::to_overlay_params) resolves them, or
  /// `None` when disabled.
  #[must_use]
  pub fn reaches(
    &self,
    border_inset: i32,
    gaps: &GapsConfig,
  ) -> Option<(f32, f32)> {
    if !self.enabled {
      return None;
    }

    #[allow(clippy::cast_precision_loss)]
    let width = self.width.to_px(0, None) as f32;

    Some((
      width,
      self.glow.to_border_glow(width, border_inset, gaps).reach,
    ))
  }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct HideTitleBarEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct CornerEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// Style of the window corners.
  pub style: CornerStyle,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct TransparencyEffectConfig {
  /// Whether to enable the effect.
  pub enabled: bool,

  /// The opacity to apply.
  pub opacity: OpacityValue,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct WindowRuleConfig {
  pub commands: Vec<InvokeCommand>,

  #[serde(rename = "match")]
  pub match_window: Vec<WindowMatchConfig>,

  #[serde(default = "default_window_rule_on")]
  pub on: Vec<WindowRuleEvent>,

  #[serde(default = "default_bool::<true>")]
  pub run_once: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowMatchConfig {
  pub window_process: Option<MatchType>,
  pub window_class: Option<MatchType>,
  pub window_title: Option<MatchType>,
}

/// Due to limitations in `serde_yaml`, we need to use an untagged enum
/// instead of a regular enum for serialization. Using a regular enum
/// causes issues with flow-style objects in YAML.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum MatchType {
  Equals { equals: String },
  Includes { includes: String },
  Regex { regex: String },
  NotEquals { not_equals: String },
  NotRegex { not_regex: String },
}

impl MatchType {
  /// Whether the given value is a match for the match type.
  #[must_use]
  pub fn is_match(&self, value: &str) -> bool {
    match self {
      MatchType::Equals { equals } => value == equals,
      MatchType::Includes { includes } => value.contains(includes),
      MatchType::Regex { regex } => {
        regex::Regex::new(regex).is_ok_and(|re| re.is_match(value))
      }
      MatchType::NotEquals { not_equals } => value != not_equals,
      MatchType::NotRegex { not_regex } => {
        regex::Regex::new(not_regex).is_ok_and(|re| !re.is_match(value))
      }
    }
  }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowRuleEvent {
  /// When a window receives native focus.
  Focus,

  /// When a window is initially managed.
  Manage,

  /// When the title of a window changes.
  TitleChange,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct WorkspaceConfig {
  pub name: String,

  #[serde(default)]
  pub display_name: Option<String>,

  #[serde(default)]
  pub bind_to_monitor: Option<u32>,

  #[serde(default = "default_bool::<false>")]
  pub keep_alive: bool,

  /// Overrides `general.default_layout` for this workspace.
  #[serde(default)]
  pub layout: Option<Layout>,
}

/// The special workspace: a scratch workspace outside the `workspaces`
/// list, summoned onto the focused monitor.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct SpecialWorkspaceConfig {
  /// Name to address it by. Must not be numeric or a `workspaces` name.
  pub name: String,

  pub display_name: Option<String>,

  pub layout: Layout,
}

impl Default for SpecialWorkspaceConfig {
  fn default() -> Self {
    Self {
      name: "special".to_string(),
      display_name: None,
      layout: Layout::Scrolling,
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct AnimationsConfig {
  /// Animation settings for pure window translations (position changes
  /// only).
  pub window_move: AnimationTypeConfig,
  /// Animation settings for how a scrolling layout's columns move and
  /// resize, the strip scrolling included.
  pub scroll: AnimationTypeConfig,
  /// Animation settings for operations that change window size.
  pub window_resize: WindowResizeConfig,
  /// Animation settings for a window going in or out of fullscreen via
  /// `set-fullscreen`/`toggle-fullscreen`.
  pub window_fullscreen: WindowFullscreenConfig,
  /// Animation settings for when a new window appears.
  pub window_open: WindowOpenConfig,
  /// Animation settings for workspace-switch slide transitions.
  pub workspace_switch: WorkspaceSwitchAnimationConfig,
  /// Animation settings for when a window is closed.
  pub window_close: WindowCloseConfig,
  /// Animation settings for when a window is minimized or restored.
  pub window_minimize: WindowMinimizeConfig,
  /// Animation settings for a window's effects changing as it gains or
  /// loses focus.
  pub focus_change: FocusChangeAnimationConfig,
  /// Particle bursts as windows are resized or closed, and how every
  /// burst looks, the overview's too.
  pub particles: ParticlesConfig,
}

impl Default for AnimationsConfig {
  fn default() -> Self {
    AnimationsConfig {
      window_move: AnimationTypeConfig::default(),
      scroll: AnimationTypeConfig {
        duration_ms: 220,
        easing: EasingFunction::Spring(SpringParams::default()),
        ..AnimationTypeConfig::default()
      },
      window_resize: WindowResizeConfig::default(),
      window_fullscreen: WindowFullscreenConfig::default(),
      window_open: WindowOpenConfig::default(),
      workspace_switch: WorkspaceSwitchAnimationConfig::default(),
      window_close: WindowCloseConfig::default(),
      window_minimize: WindowMinimizeConfig::default(),
      focus_change: FocusChangeAnimationConfig::default(),
      particles: ParticlesConfig::default(),
    }
  }
}

/// Particle bursts as windows are resized or closed, played by the
/// compositor. Its look applies to the overview's bursts too (see
/// `OverviewEffects`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct ParticlesConfig {
  /// Particles thrown off the edges a resize moves, as it lands.
  pub on_resize: ParticleEffects,
  /// Particles thrown off the edges of a moved window facing the way it
  /// went, as it lands.
  pub on_move: ParticleEffects,
  /// Particles thrown off a new window's edges, once it is in place.
  pub on_open: ParticleEffects,
  /// Particles thrown off a window's edges where it closes.
  pub on_close: ParticleEffects,
  /// Particles thrown off the edges of the window that takes focus.
  pub on_focus: ParticleEffects,
  /// Particles thrown off the windows of the workspace switched to, or
  /// out of the middle of its monitor without any, as the switch lands.
  pub on_workspace_switch: ParticleEffects,
  /// Color of the particles. By default each window's border color (white
  /// without a border), and the overview's accent color in the overview.
  pub color: Option<Color>,
  /// Diameter of a particle.
  pub size: LengthValue,
  /// How many particles, as a multiple of each style's own amount, up to
  /// `4`.
  pub density: f32,
  /// How long a particle lasts, give or take.
  pub duration_ms: u32,
}

impl ParticlesConfig {
  /// How every burst looks, wherever it is thrown off.
  #[must_use]
  pub fn look(&self) -> ParticleLook {
    #[allow(clippy::cast_precision_loss)]
    let size = self.size.to_px(0, None) as f32;

    ParticleLook {
      color: self.color,
      size,
      density: self.density,
      duration: std::time::Duration::from_millis(u64::from(
        self.duration_ms,
      )),
    }
  }
}

impl Default for ParticlesConfig {
  fn default() -> Self {
    ParticlesConfig {
      on_resize: ParticleEffects::NONE,
      on_move: ParticleEffects::NONE,
      on_open: ParticleEffects::NONE,
      on_close: ParticleEffects::NONE,
      on_focus: ParticleEffects::NONE,
      on_workspace_switch: ParticleEffects::NONE,
      color: None,
      size: LengthValue::from_px(5),
      density: 1.0,
      duration_ms: 650,
    }
  }
}

/// Animation settings for a window's border, backdrop and transparency
/// blending from one focus state's to the other's.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FocusChangeAnimationConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
}

impl Default for FocusChangeAnimationConfig {
  fn default() -> Self {
    FocusChangeAnimationConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.0, 0.0, 0.58, 1.0),
    }
  }
}

/// Spatial style for window open/close transitions.
///
/// Used by both `WindowOpenConfig.style` and `WindowCloseConfig.style` so
/// the same values apply symmetrically: a window that opens with
/// `slide_right` (entering from the right) closes with `slide_right`
/// (exiting to the right).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowTransitionStyle {
  /// Slide in/out from/to the right edge (default).
  #[default]
  #[serde(alias = "right")]
  SlideRight,
  /// Slide in/out from/to the left edge.
  #[serde(alias = "left")]
  SlideLeft,
  /// Slide in/out from/to the top edge.
  #[serde(alias = "top")]
  SlideTop,
  /// Slide in/out from/to the bottom edge.
  #[serde(alias = "bottom")]
  SlideBottom,
  /// No positional movement. Combine with `opacity_from`/`opacity_to` for
  /// a pure fade. Accepts `"fade"` as a legacy alias.
  #[serde(alias = "fade")]
  None,
  /// Zoom in/out from the window center. Combine with
  /// `opacity_from`/`opacity_to` to also fade while zooming.
  Zoom,
  /// Turn about the window's vertical middle, edge-on when away, seen in
  /// perspective.
  Flip,
  /// Swing about the window's left edge like a door, turned away when
  /// away, seen in perspective.
  Door,
  /// Turn in its own plane while shrinking a little.
  Spin,
}

impl WindowTransitionStyle {
  /// Returns `true` when the style has no positional slide component.
  ///
  /// Stationary styles keep the surrogate at the window's final position
  /// for the full animation; the surrogate window itself never moves.
  #[must_use]
  pub fn is_stationary(&self) -> bool {
    matches!(
      self,
      Self::None | Self::Zoom | Self::Flip | Self::Door | Self::Spin
    )
  }

  /// Whether the style turns the window, which a DWM thumbnail can't: it
  /// is drawn from a capture of the window instead, and fades in place
  /// where it can't be captured.
  #[must_use]
  pub fn is_turned(&self) -> bool {
    matches!(self, Self::Flip | Self::Door | Self::Spin)
  }
}

/// Resolved parameters for a one-shot window transition.
///
/// `window_open` and `window_minimize` drive the same entry animation and
/// `window_close`/`window_minimize` the same exit animation; they differ
/// only in which config block supplies the values. Resolving to this
/// struct lets one driver serve all of them instead of branching on the
/// config type.
#[derive(Clone, Debug)]
pub struct WindowTransitionParams {
  pub duration_ms: u32,
  pub easing: EasingFunction,
  pub style: WindowTransitionStyle,
  /// Opacity at the away end of the transition -- the value a window
  /// enters from and exits to.
  pub away_opacity: f32,
  /// For `zoom`: scale at the away end, 0.0 (from nothing) to 1.0.
  pub away_scale: f32,
}

impl WindowTransitionParams {
  #[must_use]
  pub fn from_open(config: &WindowOpenConfig) -> Self {
    Self {
      duration_ms: config.duration_ms,
      easing: config.easing.clone(),
      style: config.style.clone(),
      away_opacity: config.opacity_from,
      away_scale: config.zoom_from.clamp(0.0, 1.0),
    }
  }

  #[must_use]
  pub fn from_close(config: &WindowCloseConfig) -> Self {
    Self {
      duration_ms: config.duration_ms,
      easing: config.easing.clone(),
      style: config.style.clone(),
      away_opacity: config.opacity_to,
      away_scale: config.zoom_to.clamp(0.0, 1.0),
    }
  }

  #[must_use]
  pub fn from_minimize(config: &WindowMinimizeConfig) -> Self {
    Self {
      duration_ms: config.duration_ms,
      easing: config.easing.clone(),
      style: config.style.clone(),
      away_opacity: config.opacity_to,
      away_scale: config.zoom_to.clamp(0.0, 1.0),
    }
  }

  /// A restore from minimized: the minimize played backwards, its curve
  /// included (see [`EasingFunction::time_reversed`]).
  #[must_use]
  pub fn from_restore(config: &WindowMinimizeConfig) -> Self {
    Self {
      easing: config.easing.time_reversed(),
      ..Self::from_minimize(config)
    }
  }
}

/// Animation settings for when a new window appears.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowOpenConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Transition type for the open animation.
  ///
  /// - `slide_right` (default): slides in from the right.
  /// - `slide_left` / `slide_top` / `slide_bottom`: slide from that edge.
  /// - `none` / `fade`: no slide; combine with `opacity_from` for a pure
  ///   fade-in.
  /// - `zoom`: zoom in from the window center.
  /// - `flip` / `door` / `spin`: turn into place (see
  ///   [`WindowTransitionStyle::is_turned`]).
  ///
  /// Accepts `direction` as a legacy alias for this key.
  #[serde(alias = "direction")]
  pub style: WindowTransitionStyle,
  /// Starting opacity (0.0–1.0). At `1.0` no fade is applied; at `0.0`
  /// the window fades in from fully transparent. Can be combined with
  /// any style.
  pub opacity_from: f32,
  /// For `zoom`: scale the window grows from (0.0-1.0). At `0.8` with
  /// `opacity_from: 0.0` it pops in from 80% while fading in.
  pub zoom_from: f32,
}

impl Default for WindowOpenConfig {
  fn default() -> Self {
    WindowOpenConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.16, 1.0, 0.3, 1.0),
      style: WindowTransitionStyle::SlideRight,
      opacity_from: 1.0,
      zoom_from: 0.0,
    }
  }
}

/// Animation settings for when a window is closed.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowCloseConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Transition type for the close animation.
  ///
  /// - `none` / `fade` (default): no positional movement; combine with
  ///   `opacity_to` for a pure fade-out.
  /// - `zoom`: zoom out from the window center.
  /// - `slide_right` / `slide_left` / `slide_top` / `slide_bottom`: slide
  ///   off that edge.
  /// - `flip` / `door` / `spin`: turn away.
  pub style: WindowTransitionStyle,
  /// Final opacity (0.0–1.0). At `0.0` the window fades to fully
  /// transparent; at `1.0` no fade is applied.
  pub opacity_to: f32,
  /// For `zoom`: scale the window shrinks to (0.0-1.0).
  pub zoom_to: f32,
}

impl Default for WindowCloseConfig {
  fn default() -> Self {
    WindowCloseConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.32, 0.0, 0.67, 0.0),
      style: WindowTransitionStyle::None,
      opacity_to: 0.0,
      zoom_to: 0.0,
    }
  }
}

/// Animation settings for when a window is minimized or restored from
/// minimized.
///
/// One block drives both directions, the same way `WindowTransitionStyle`
/// is shared between open and close: a window that minimizes with
/// `slide_bottom` (exiting toward the bottom edge) restores by entering
/// from that same edge. `opacity_to` is the minimize-out target, and is
/// played in reverse as the restore-in starting opacity. So is `easing`,
/// time-reversed: an ease-in minimize restores easing out.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowMinimizeConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Transition style for the minimize/restore animation.
  ///
  /// - `zoom` (default): shrink toward the window center on minimize,
  ///   grow back out on restore.
  /// - `slide_bottom` / `slide_top` / `slide_left` / `slide_right`: slide
  ///   off that edge on minimize, and back in from it on restore.
  /// - `none` / `fade`: no movement; combine with `opacity_to` for a pure
  ///   fade.
  /// - `flip` / `door` / `spin`: turn away on minimize. A restore fades
  ///   in place instead: a minimized window can't be captured.
  pub style: WindowTransitionStyle,
  /// Opacity at the end of the minimize animation (0.0-1.0), and at the
  /// start of the restore animation. At `0.0` the window fades fully
  /// out; at `1.0` no fade is applied.
  pub opacity_to: f32,
  /// For `zoom`: scale at the end of the minimize, and at the start of
  /// the restore (0.0-1.0).
  pub zoom_to: f32,
}

impl Default for WindowMinimizeConfig {
  fn default() -> Self {
    WindowMinimizeConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.32, 0.0, 0.67, 0.0),
      style: WindowTransitionStyle::Zoom,
      opacity_to: 0.0,
      zoom_to: 0.0,
    }
  }
}

/// Motion style of the workspace-switch transition.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSwitchStyle {
  /// Workspaces slide along the axis set by `direction` (default).
  #[default]
  Slide,
  /// Pure crossfade; no positional slide. Both surrogates stay in place
  /// and their opacities are driven by `opacity_outgoing` /
  /// `opacity_incoming`.
  Fade,
  /// Outgoing workspace shrinks to the monitor center; incoming expands
  /// from it. Opacities are also animated via `opacity_outgoing` /
  /// `opacity_incoming`.
  Zoom,
  /// Swaps the workspaces in a single frame, without motion. Surrogates
  /// draw the windows while the real ones are hidden and shown, so the
  /// switch never shows half done. Ignores `duration_ms`, `easing` and
  /// the opacities.
  ///
  /// `iris`, a since-removed style that covered the switch with a
  /// snapshot of the monitor, parses as this.
  #[serde(alias = "iris")]
  Cut,
  /// The incoming workspace slides a short way in along `direction` while
  /// fading in, and the outgoing one a short way out while fading out.
  /// Ignores the opacities.
  Drift,
  /// The incoming workspace grows to full size from slightly smaller
  /// while fading in, and the outgoing one grows slightly past full
  /// size while fading out. Ignores the opacities.
  SoftZoom,
}

impl WorkspaceSwitchStyle {
  /// Whether incoming windows start on screen, rather than a whole monitor
  /// away as a full slide's do.
  #[must_use]
  pub fn starts_on_screen(&self) -> bool {
    !matches!(self, Self::Slide)
  }
}

/// Slide axis for the `slide` workspace-switch style.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceSwitchDirection {
  /// Slide left/right (default).
  #[default]
  Horizontal,
  /// Slide up/down.
  Vertical,
}

/// Animation config for workspace-switch transitions.
///
/// Outgoing workspaces translate off-screen (for the `slide` style) or
/// stay in place (for `fade`/`zoom`) while the incoming workspace slides
/// or crossfades in, all constrained to the monitor on which the switch
/// occurs.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WorkspaceSwitchAnimationConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Motion type: `slide` (default), `fade`, `zoom`, `drift`,
  /// `soft_zoom`, or `cut`.
  pub style: WorkspaceSwitchStyle,
  /// Slide axis when `style` is `slide`: `horizontal` (default) or
  /// `vertical`.
  pub direction: WorkspaceSwitchDirection,
  /// Opacity at the end of the outgoing workspace's animation (0.0–1.0).
  ///
  /// At `1.0` (default) the outgoing workspace stays fully opaque. At
  /// `0.0` it fades out to transparent. Any value in between produces a
  /// partial fade. Applies to all `style` values.
  pub opacity_outgoing: f32,
  /// Opacity at the start of the incoming workspace's animation
  /// (0.0–1.0).
  ///
  /// At `1.0` (default) the incoming workspace starts fully opaque. At
  /// `0.0` it fades in from transparent. Any value in between produces
  /// a partial fade. Applies to all `style` values.
  pub opacity_incoming: f32,
  /// Amount of workspace-level scale applied during `slide` transitions.
  ///
  /// The outgoing workspace shrinks from `1.0` to `1.0 - zoom_factor` as
  /// it exits; the incoming grows from `1.0 - zoom_factor` to `1.0` as
  /// it enters. Scaling is from the monitor center so all windows move
  /// inward together, preserving the workspace-as-a-panel illusion. Only
  /// used by the `slide` style. Valid range: `0.0` (no zoom)
  /// to `1.0` (collapses to a point). Recommended range: `0.05`–`0.15`
  /// for a subtle depth effect.
  pub zoom_factor: f32,
}

impl Default for WorkspaceSwitchAnimationConfig {
  fn default() -> Self {
    WorkspaceSwitchAnimationConfig {
      enabled: true,
      duration_ms: 250,
      easing: EasingFunction::CubicBezier(0.16, 1.0, 0.3, 1.0),
      style: WorkspaceSwitchStyle::default(),
      direction: WorkspaceSwitchDirection::default(),
      opacity_outgoing: 1.0,
      opacity_incoming: 1.0,
      zoom_factor: 0.0,
    }
  }
}

impl WorkspaceSwitchAnimationConfig {
  /// How long the switch plays: not at all for a cut, which lands on its
  /// first frame.
  #[must_use]
  pub fn effective_duration_ms(&self) -> u32 {
    match self.style {
      WorkspaceSwitchStyle::Cut => 0,
      _ => self.easing.duration_ms(self.duration_ms),
    }
  }

  /// Opacities the outgoing workspace ends at and the incoming one starts
  /// at: none for the styles that always fade both, else as configured.
  #[must_use]
  pub fn effective_opacities(&self) -> (f32, f32) {
    match self.style {
      WorkspaceSwitchStyle::Drift | WorkspaceSwitchStyle::SoftZoom => {
        (0.0, 0.0)
      }
      _ => (self.opacity_outgoing, self.opacity_incoming),
    }
  }
}

/// Animation settings for window move operations.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct AnimationTypeConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Minimum pixel distance required to trigger movement animations.
  /// Helps prevent animations from starting on very small position
  /// changes. Increase this value on high-DPI displays to reduce
  /// sensitivity.
  pub threshold_px: u32,
}

impl Default for AnimationTypeConfig {
  fn default() -> Self {
    AnimationTypeConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.42, 0.0, 0.58, 1.0),
      threshold_px: 10,
    }
  }
}

/// Animation settings for window resize operations.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowResizeConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// Minimum pixel distance required to trigger resize animations.
  /// Increase this value on high-DPI displays to reduce sensitivity.
  pub threshold_px: u32,
  /// How a window's content is shown while its size animates.
  pub style: ResizeStyle,
}

impl Default for WindowResizeConfig {
  fn default() -> Self {
    WindowResizeConfig {
      enabled: true,
      duration_ms: 150,
      easing: EasingFunction::CubicBezier(0.42, 0.0, 0.58, 1.0),
      threshold_px: 10,
      style: ResizeStyle::default(),
    }
  }
}

/// Animation settings for a window going in or out of fullscreen.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct WindowFullscreenConfig {
  pub enabled: bool,
  pub duration_ms: u32,
  pub easing: EasingFunction,
  /// How the window's content is shown while it grows or shrinks.
  /// Defaults to `zoom`: `fill` would paint most of the monitor in the
  /// window's edge color until the app has redrawn at its new size, and
  /// `stretch` squashes a tile's content to the monitor's proportions.
  pub style: ResizeStyle,
}

impl Default for WindowFullscreenConfig {
  fn default() -> Self {
    WindowFullscreenConfig {
      enabled: true,
      duration_ms: 250,
      easing: EasingFunction::CubicBezier(0.2, 0.0, 0.0, 1.0),
      style: ResizeStyle::Zoom,
    }
  }
}

/// How a window's content is shown while its size animates.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq,
)]
#[serde(rename_all = "snake_case")]
pub enum ResizeStyle {
  /// Content stays at its real size: a growing window reveals it as the
  /// app catches up, with the uncovered strip filled in the window's
  /// sampled edge color; a shrinking one is clipped. The real window is
  /// resized late in the animation.
  #[default]
  Fill,
  /// Content is scaled to the animated size. The real window is sent its
  /// final size on the first frame, and no edge color is sampled. With
  /// peeks (the default), the picture always covers the moving tile and
  /// its scale eases, rather than steps, as the app's new content
  /// arrives.
  Stretch,
  /// As `Stretch`, but scaled evenly on both axes, so the content keeps
  /// its proportions, cut at the window's right and bottom edges where it
  /// reaches past them.
  Zoom,
}

/// Easing function for animations.
///
/// Named aliases map to their CSS cubic-bezier equivalents and can be used
/// interchangeably with `cubic_bezier(x1, y1, x2, y2)` notation:
/// `linear`, `ease_in`, `ease_out`, `ease_in_out`,
/// `ease_in_cubic`, `ease_out_cubic`, `ease_in_out_cubic`,
/// `ease_out_spring`, `snappy` (a fast start and a crisp stop, no
/// overshoot). A physical spring is written
/// `spring(damping_ratio, stiffness, epsilon)`, or just `spring`.
#[derive(Clone, Debug, PartialEq)]
pub enum EasingFunction {
  /// CSS cubic bezier curve: `cubic_bezier(x1, y1, x2, y2)`.
  ///
  /// Control points `(x1, y1)` and `(x2, y2)` define the shape between
  /// the implicit anchors `(0, 0)` and `(1, 1)`. `x1` and `x2` must be
  /// in `[0, 1]`; `y1` and `y2` may exceed that range to produce
  /// overshoot.
  CubicBezier(f32, f32, f32, f32),
  /// Exponentially-decaying spring. Overshoots past 1.0 and oscillates
  /// before settling. Runs to full wall-clock duration to preserve the
  /// bounce.
  EaseOutSpring,
  /// A damped spring pulled to the target. Lasts as long as it takes to
  /// settle, whatever the configured duration.
  Spring(SpringParams),
}

/// A damped spring from 0 to 1, of unit mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {
  /// 1 settles as fast as possible without overshooting; less bounces,
  /// more creeps in.
  pub damping_ratio: f32,

  pub stiffness: f32,

  /// How close to the target, as a fraction of the way, counts as there.
  pub epsilon: f32,

  /// Speed at the start, in progress per second: nonzero for a movement
  /// that takes over from one still under way.
  pub initial_velocity: f32,
}

impl Default for SpringParams {
  fn default() -> Self {
    Self {
      damping_ratio: 1.,
      stiffness: 800.,
      epsilon: 0.0001,
      initial_velocity: 0.,
    }
  }
}

/// Longest a spring is let run, for ones that never settle.
const MAX_SPRING_SECS: f64 = 10.;

impl SpringParams {
  /// Decay rate and natural frequency.
  fn rates(&self) -> (f64, f64) {
    let stiffness = f64::from(self.stiffness.max(0.));
    let omega = stiffness.sqrt();
    (f64::from(self.damping_ratio.max(0.)) * omega, omega)
  }

  /// Progress `secs` in, from 0 toward 1.
  #[must_use]
  #[allow(clippy::cast_possible_truncation)]
  pub fn value_at(&self, secs: f32) -> f32 {
    let t = f64::from(secs.max(0.));
    let (beta, omega) = self.rates();
    let (x0, v0) = (-1., f64::from(self.initial_velocity));
    let envelope = (-beta * t).exp();

    let offset = if (beta - omega).abs() <= 1e-6 * omega.max(1.) {
      envelope * (x0 + (beta * x0 + v0) * t)
    } else if beta < omega {
      let omega1 = (omega * omega - beta * beta).sqrt();
      envelope
        * (x0 * (omega1 * t).cos()
          + (beta * x0 + v0) / omega1 * (omega1 * t).sin())
    } else {
      // As two decaying exponentials, which unlike the hyperbolic form
      // can't overflow.
      let omega2 = (beta * beta - omega * omega).sqrt();
      let (slow, fast) = (omega2 - beta, -omega2 - beta);
      let c1 = (v0 - fast * x0) / (slow - fast);
      c1 * (slow * t).exp() + (x0 - c1) * (fast * t).exp()
    };

    (1. + offset) as f32
  }

  /// How long it takes to come within `epsilon` of 1 for good.
  #[must_use]
  pub fn duration(&self) -> std::time::Duration {
    let (beta, omega) = self.rates();
    let (x0, v0) = (-1_f64, f64::from(self.initial_velocity));
    let epsilon = f64::from(self.epsilon.max(1e-9));

    let secs = if beta <= 0. {
      MAX_SPRING_SECS
    } else if beta <= omega {
      // The offset is at most the decaying envelope times
      // `|x0| + |beta * x0 + v0| * min(t, 1 / omega1)`, whose root is
      // found in a few steps since it grows only logarithmically.
      let drift = (beta * x0 + v0).abs();
      let reach = if beta < omega {
        1. / (omega * omega - beta * beta).sqrt()
      } else {
        f64::INFINITY
      };

      (0..8).fold((1. / epsilon).ln() / beta, |secs, _| {
        ((x0.abs() + drift * secs.clamp(0., reach)) / epsilon).ln() / beta
      })
    } else {
      let omega2 = (beta * beta - omega * omega).sqrt();
      let (slow, fast) = (omega2 - beta, -omega2 - beta);
      let c1 = (v0 - fast * x0) / (slow - fast);
      let amplitude = (c1.abs() + (x0 - c1).abs()).max(1.);
      (amplitude / epsilon).ln() / -slow
    };

    // `Duration` panics on NaN, which a spring's odd parameters could
    // still give.
    std::time::Duration::try_from_secs_f64(secs.clamp(0., MAX_SPRING_SECS))
      .unwrap_or(std::time::Duration::from_secs_f64(MAX_SPRING_SECS))
  }

  /// Whether it goes past 1 before settling.
  #[must_use]
  pub fn can_overshoot(&self) -> bool {
    let (beta, omega) = self.rates();
    let v0 = f64::from(self.initial_velocity);

    // Overdamped and critically damped springs cross over only when they
    // start out faster than their quickest decay.
    beta < omega * (1. - 1e-6)
      || v0 > beta + (beta * beta - omega * omega).max(0.).sqrt()
  }
}

impl Default for EasingFunction {
  fn default() -> Self {
    EasingFunction::CubicBezier(0.42, 0.0, 0.58, 1.0) // ease_in_out
  }
}

impl Eq for EasingFunction {}

impl EasingFunction {
  /// Returns `true` when this function can produce values outside `[0,
  /// 1]`.
  ///
  /// Non-overshooting functions are cut off at 99% eased progress to avoid
  /// the "stuck at destination" look. Overshooting ones run to full
  /// wall-clock duration to preserve their bounce.
  #[must_use]
  pub fn can_overshoot(&self) -> bool {
    match self {
      EasingFunction::EaseOutSpring => true,
      EasingFunction::CubicBezier(_, y1, _, y2) => {
        *y1 < 0.0 || *y1 > 1.0 || *y2 < 0.0 || *y2 > 1.0
      }
      EasingFunction::Spring(spring) => spring.can_overshoot(),
    }
  }

  /// How long an animation with this easing lasts, given the configured
  /// `duration_ms`: a spring takes as long as it needs to settle, unless
  /// that is 0, which makes any animation instant.
  #[must_use]
  pub fn duration_ms(&self, duration_ms: u32) -> u32 {
    match self {
      EasingFunction::Spring(spring) if duration_ms > 0 => {
        u32::try_from(spring.duration().as_millis()).unwrap_or(u32::MAX)
      }
      _ => duration_ms,
    }
  }

  /// The curve played backwards in time, whose value at `t` is `1 -
  /// self(1 - t)`: an ease-in becomes the matching ease-out. Named curves
  /// are beziers already. A spring is left as it is, as is
  /// `EaseOutSpring`: reversed, either would wind up before it moved.
  #[must_use]
  pub fn time_reversed(&self) -> Self {
    match self {
      EasingFunction::CubicBezier(x1, y1, x2, y2) => {
        EasingFunction::CubicBezier(1. - x2, 1. - y2, 1. - x1, 1. - y1)
      }
      EasingFunction::EaseOutSpring | EasingFunction::Spring(_) => {
        self.clone()
      }
    }
  }
}

impl<'de> Deserialize<'de> for EasingFunction {
  fn deserialize<D: serde::Deserializer<'de>>(
    d: D,
  ) -> Result<Self, D::Error> {
    let s = String::deserialize(d)?;
    // Named aliases expand to their CSS cubic-bezier control points.
    match s.as_str() {
      "linear" => Ok(EasingFunction::CubicBezier(0.0, 0.0, 1.0, 1.0)),
      "ease_in_out" => {
        Ok(EasingFunction::CubicBezier(0.42, 0.0, 0.58, 1.0))
      }
      "ease_in" => Ok(EasingFunction::CubicBezier(0.42, 0.0, 1.0, 1.0)),
      "ease_out" => Ok(EasingFunction::CubicBezier(0.0, 0.0, 0.58, 1.0)),
      "ease_in_out_cubic" => {
        Ok(EasingFunction::CubicBezier(0.65, 0.0, 0.35, 1.0))
      }
      "ease_in_cubic" => {
        Ok(EasingFunction::CubicBezier(0.32, 0.0, 0.67, 0.0))
      }
      "ease_out_cubic" => {
        Ok(EasingFunction::CubicBezier(0.33, 1.0, 0.68, 1.0))
      }
      "ease_out_spring" => Ok(EasingFunction::EaseOutSpring),
      "snappy" => Ok(EasingFunction::CubicBezier(0.16, 1.0, 0.3, 1.0)),
      "spring" => Ok(EasingFunction::Spring(SpringParams::default())),
      s if s.starts_with("spring(") => parse_spring(s)
        .map(EasingFunction::Spring)
        .map_err(serde::de::Error::custom),
      s => {
        if let Some(inner) = s
          .strip_prefix("cubic_bezier(")
          .and_then(|s| s.strip_suffix(')'))
        {
          let parts: Vec<&str> = inner.split(',').collect();
          if parts.len() != 4 {
            return Err(serde::de::Error::custom(
              "cubic_bezier requires exactly 4 arguments: \
               cubic_bezier(x1, y1, x2, y2)",
            ));
          }
          let mut floats = [0f32; 4];
          for (i, part) in parts.iter().enumerate() {
            floats[i] = part.trim().parse::<f32>().map_err(|_| {
              serde::de::Error::custom(format!(
                "cubic_bezier argument {} is not a valid number: {}",
                i + 1,
                part.trim()
              ))
            })?;
          }
          let [x1, y1, x2, y2] = floats;
          if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
            return Err(serde::de::Error::custom(
              "cubic_bezier x1 and x2 must be in [0, 1]",
            ));
          }
          Ok(EasingFunction::CubicBezier(x1, y1, x2, y2))
        } else {
          Err(serde::de::Error::custom(format!(
            "unknown easing function '{s}'; valid values: linear, \
             ease_in, ease_out, ease_in_out, ease_in_cubic, \
             ease_out_cubic, ease_in_out_cubic, ease_out_spring, snappy, \
             cubic_bezier(x1, y1, x2, y2), spring, \
             spring(damping_ratio, stiffness, epsilon)"
          )))
        }
      }
    }
  }
}

impl Serialize for EasingFunction {
  // Exact comparisons on purpose: only control points that are exactly a
  // named alias's are written back as that alias.
  #[allow(clippy::float_cmp)]
  fn serialize<S: serde::Serializer>(
    &self,
    s: S,
  ) -> Result<S::Ok, S::Error> {
    match self {
      EasingFunction::EaseOutSpring => s.serialize_str("ease_out_spring"),
      EasingFunction::Spring(spring) => s.serialize_str(&format!(
        "spring({}, {}, {})",
        spring.damping_ratio, spring.stiffness, spring.epsilon
      )),
      EasingFunction::CubicBezier(x1, y1, x2, y2) => {
        // Serialize back to a named alias when the control points match
        // exactly, so round-tripped configs stay human-readable.
        let repr = if *x1 == 0.0 && *y1 == 0.0 && *x2 == 1.0 && *y2 == 1.0
        {
          "linear".to_string()
        } else if *x1 == 0.42 && *y1 == 0.0 && *x2 == 0.58 && *y2 == 1.0 {
          "ease_in_out".to_string()
        } else if *x1 == 0.42 && *y1 == 0.0 && *x2 == 1.0 && *y2 == 1.0 {
          "ease_in".to_string()
        } else if *x1 == 0.0 && *y1 == 0.0 && *x2 == 0.58 && *y2 == 1.0 {
          "ease_out".to_string()
        } else if *x1 == 0.65 && *y1 == 0.0 && *x2 == 0.35 && *y2 == 1.0 {
          "ease_in_out_cubic".to_string()
        } else if *x1 == 0.32 && *y1 == 0.0 && *x2 == 0.67 && *y2 == 0.0 {
          "ease_in_cubic".to_string()
        } else if *x1 == 0.33 && *y1 == 1.0 && *x2 == 0.68 && *y2 == 1.0 {
          "ease_out_cubic".to_string()
        } else if *x1 == 0.16 && *y1 == 1.0 && *x2 == 0.3 && *y2 == 1.0 {
          "snappy".to_string()
        } else {
          format!("cubic_bezier({x1}, {y1}, {x2}, {y2})")
        };
        s.serialize_str(&repr)
      }
    }
  }
}

/// Parses `spring(damping_ratio, stiffness, epsilon)`, whose arguments may
/// also be named (e.g. `spring(stiffness=600)`), the rest defaulting.
fn parse_spring(value: &str) -> Result<SpringParams, String> {
  let inner = value
    .strip_prefix("spring(")
    .and_then(|rest| rest.strip_suffix(')'))
    .ok_or_else(|| format!("invalid spring '{value}'"))?;

  let mut spring = SpringParams::default();
  let names = ["damping_ratio", "stiffness", "epsilon"];

  for (index, argument) in inner
    .split(',')
    .map(str::trim)
    .filter(|argument| !argument.is_empty())
    .enumerate()
  {
    let (name, number) = match argument.split_once('=') {
      Some((name, number)) => (name.trim(), number.trim()),
      None => (
        *names
          .get(index)
          .ok_or_else(|| "spring takes at most 3 arguments".to_string())?,
        argument,
      ),
    };

    let number = number
      .parse::<f32>()
      .ok()
      .filter(|number| number.is_finite() && *number >= 0.)
      .ok_or_else(|| {
        format!("spring argument '{name}' is not a valid number")
      })?;

    match name {
      "damping_ratio" => spring.damping_ratio = number,
      "stiffness" if number > 0. => spring.stiffness = number,
      "stiffness" => {
        return Err("spring stiffness must be above 0".into())
      }
      // A fraction of the way, not pixels.
      "epsilon" if number > 0. && number < 1. => spring.epsilon = number,
      "epsilon" => {
        return Err("spring epsilon must be between 0 and 1".into());
      }
      _ => return Err(format!("unknown spring argument '{name}'")),
    }
  }

  Ok(spring)
}

/// Helper function for setting a default value for a boolean field.
const fn default_bool<const V: bool>() -> bool {
  V
}

/// Helper function for setting a default value for window rule events.
fn default_window_rule_on() -> Vec<WindowRuleEvent> {
  vec![WindowRuleEvent::Manage, WindowRuleEvent::TitleChange]
}

/// Helper function for serializing a vector of keybindings.
///
/// Returns a vector of strings (e.g. `["cmd+shift+a", "ctrl+shift+b"]`).
fn serialize_bindings<S>(
  bindings: &[Keybinding],
  serializer: S,
) -> Result<S::Ok, S::Error>
where
  S: serde::Serializer,
{
  let binding_strings: Vec<String> = bindings
    .iter()
    .map(|binding| {
      binding
        .keys()
        .iter()
        .map(|key| key.to_string().to_lowercase())
        .collect::<Vec<_>>()
        .join("+")
    })
    .collect();

  binding_strings.serialize(serializer)
}

/// Helper function for deserializing a vector of strings into keybindings.
///
/// Returns a vector of [`Keybinding`].
fn deserialize_bindings<'de, D>(
  deserializer: D,
) -> Result<Vec<Keybinding>, D::Error>
where
  D: serde::de::Deserializer<'de>,
{
  // Owned, as a config merged from several files is deserialized from a
  // `serde_yaml::Value`, which has no input to borrow from.
  let s: Vec<String> = serde::de::Deserialize::deserialize(deserializer)?;
  s.iter()
    .map(|keybinding_str| {
      let keys: Vec<Key> = keybinding_str
        .split('+')
        .map(|key| {
          key.trim().parse().or_else(|_| Key::try_from_literal(key))
        })
        .collect::<Result<Vec<Key>, _>>()
        .map_err(serde::de::Error::custom)?;

      Keybinding::new(keys).map_err(serde::de::Error::custom)
    })
    .collect()
}

#[cfg(test)]
mod tests {
  use std::str::FromStr;

  use wm_platform::{
    OverviewWindowHighlightStyle, OverviewWorkspaceSize,
    OverviewWorkspaces, ParticleStyle,
  };

  use super::{
    rgba, BackdropEffectConfig, BorderEffectConfig, BorderGlow,
    BorderGlowConfig, Color, EasingFunction, GapsConfig, GeneralConfig,
    GrabAndMoveConfig, GrabDraw, GrabModifier, HotCorner, LengthValue,
    OverviewConfig, OverviewEffects, OverviewEngine, OverviewLayout,
    OverviewSwitchStyle, OverviewWallpaperStyle, OverviewZoomStyle,
    ParticlesConfig, ScrollingLayoutConfig, SpringParams,
    WindowEffectConfig, WindowEffectsConfig,
    WorkspaceSwitchAnimationConfig, WorkspaceSwitchStyle,
  };

  /// Grabbing is on by default, and only `alt` and `win` are modifiers.
  #[test]
  fn grab_and_move_is_on_by_default_with_alt_or_win() {
    let general: GeneralConfig =
      serde_json::from_value(serde_json::json!({}))
        .expect("empty general config should parse");
    assert_eq!(general.grab_and_move, GrabAndMoveConfig::default());
    assert!(general.grab_and_move.enabled);

    let config: GrabAndMoveConfig = serde_json::from_value(
      serde_json::json!({ "enabled": true, "modifier": "win" }),
    )
    .expect("grab config should parse");
    assert_eq!(
      config,
      GrabAndMoveConfig {
        enabled: true,
        modifier: GrabModifier::Win,
        resize: true,
        draw: GrabDraw::Live,
      }
    );

    let ctrl = serde_json::from_value::<GrabAndMoveConfig>(
      serde_json::json!({ "modifier": "ctrl" }),
    );
    assert!(ctrl.is_err());
  }

  /// Resizes are drawn live unless `draw` asks for peeks.
  #[test]
  fn grab_resizes_draw_live_by_default() {
    let config: GrabAndMoveConfig =
      serde_json::from_value(serde_json::json!({ "draw": "peeks" }))
        .expect("grab config should parse");
    assert_eq!(config.draw, GrabDraw::Peeks);
    assert_eq!(GrabAndMoveConfig::default().draw, GrabDraw::Live);
  }

  /// A cut lands at once whatever its duration, and `iris`, the removed
  /// style it replaced, parses as one, so configs naming it keep loading.
  #[test]
  fn cut_ignores_duration_and_replaces_iris() {
    for style in ["cut", "iris"] {
      let config: WorkspaceSwitchAnimationConfig =
        serde_json::from_value(serde_json::json!({
          "style": style,
          "duration_ms": 300,
        }))
        .expect("style should parse");

      assert_eq!(config.style, WorkspaceSwitchStyle::Cut);
      assert_eq!(config.effective_duration_ms(), 0);
    }

    let slide = WorkspaceSwitchAnimationConfig::default();
    assert_eq!(slide.effective_duration_ms(), slide.duration_ms);
  }

  /// `drift` and `soft_zoom` always fade both workspaces fully, whatever
  /// the configured opacities; other styles keep them.
  #[test]
  fn drift_and_soft_zoom_always_fade() {
    for (style, expected) in [
      ("drift", WorkspaceSwitchStyle::Drift),
      ("soft_zoom", WorkspaceSwitchStyle::SoftZoom),
    ] {
      let config: WorkspaceSwitchAnimationConfig =
        serde_json::from_value(serde_json::json!({
          "style": style,
          "opacity_outgoing": 1.0,
          "opacity_incoming": 1.0,
        }))
        .expect("style should parse");

      assert_eq!(config.style, expected);
      assert_eq!(config.effective_opacities(), (0.0, 0.0));
      assert!(config.style.starts_on_screen());
    }

    let fade = WorkspaceSwitchAnimationConfig {
      style: WorkspaceSwitchStyle::Fade,
      opacity_outgoing: 0.5,
      ..WorkspaceSwitchAnimationConfig::default()
    };
    assert_eq!(fade.effective_opacities(), (0.5, 1.0));
    assert!(!WorkspaceSwitchStyle::Slide.starts_on_screen());
  }

  fn easing(value: &str) -> Result<EasingFunction, serde_json::Error> {
    serde_json::from_value(serde_json::Value::String(value.to_string()))
  }

  #[test]
  fn springs_parse_by_position_name_or_default() {
    let EasingFunction::Spring(spring) =
      easing("spring(0.8, 600, 0.001)").unwrap()
    else {
      panic!("not a spring");
    };
    assert_eq!(
      (spring.damping_ratio, spring.stiffness, spring.epsilon),
      (0.8, 600., 0.001)
    );

    let EasingFunction::Spring(spring) =
      easing("spring(stiffness=500)").unwrap()
    else {
      panic!("not a spring");
    };
    assert_eq!(spring.stiffness, 500.);
    assert_eq!(spring.damping_ratio, 1.);

    assert_eq!(
      easing("spring").unwrap(),
      EasingFunction::Spring(SpringParams::default())
    );
    assert!(easing("spring(1, 0)").is_err());
    assert!(easing("spring(1, 2, 3, 4)").is_err());
    assert!(easing("spring(bounce=1)").is_err());
    assert!(easing("spring(1, 800, 1.06)").is_err());
    assert!(easing("spring(epsilon=0)").is_err());
  }

  #[test]
  fn a_spring_with_an_odd_epsilon_still_has_a_duration() {
    for (damping_ratio, epsilon, initial_velocity) in [
      (1., 1.06, 0.),
      (0.8, 1.5, -10.),
      (0.8, 2., 8.),
      (0.8, 2., 35.),
    ] {
      let spring = SpringParams {
        damping_ratio,
        epsilon,
        initial_velocity,
        ..SpringParams::default()
      };
      assert!(spring.duration().as_secs_f64() <= 10.);
    }
  }

  #[test]
  fn a_spring_runs_from_zero_to_one_and_settles() {
    let spring = SpringParams::default();
    let duration = spring.duration().as_secs_f32();

    assert!(spring.value_at(0.).abs() < 1e-6);
    assert!((spring.value_at(duration) - 1.).abs() < 1e-3);
    assert!(!spring.can_overshoot());

    // Critically damped from rest, it never goes past the target.
    let mut previous = 0.;
    for step in 1..=100 {
      #[allow(clippy::cast_precision_loss)]
      let value = spring.value_at(duration * step as f32 / 100.);
      assert!(value >= previous && value <= 1.);
      previous = value;
    }
  }

  #[test]
  fn bouncy_and_fast_starting_springs_overshoot() {
    let bouncy = SpringParams {
      damping_ratio: 0.5,
      ..SpringParams::default()
    };
    assert!(bouncy.can_overshoot());
    let peak = (1..200)
      .map(|ms| {
        #[allow(clippy::cast_precision_loss)]
        bouncy.value_at(ms as f32 / 1000.)
      })
      .fold(0_f32, f32::max);
    assert!(peak > 1.);

    let fast = SpringParams {
      initial_velocity: 100.,
      ..SpringParams::default()
    };
    assert!(fast.can_overshoot());

    let overdamped = SpringParams {
      damping_ratio: 3.,
      ..SpringParams::default()
    };
    assert!(!overdamped.can_overshoot());
    let duration = overdamped.duration().as_secs_f32();
    assert!((overdamped.value_at(duration) - 1.).abs() < 1e-3);
  }

  #[test]
  fn springs_last_until_settled_whatever_the_duration() {
    let spring = EasingFunction::Spring(SpringParams::default());
    let duration = spring.duration_ms(150);
    assert!((300..500).contains(&duration), "{duration}");
    assert_eq!(spring.duration_ms(0), 0, "still instant");

    let bezier = EasingFunction::CubicBezier(0.4, 0., 0.2, 1.);
    assert_eq!(bezier.duration_ms(150), 150);
  }

  #[test]
  fn scrolling_struts_take_either_side_alone() {
    let config: ScrollingLayoutConfig = serde_json::from_value(
      serde_json::json!({ "struts": { "right": "5%" } }),
    )
    .unwrap();

    assert_eq!(config.struts.left.to_px(1000, None), 0);
    assert_eq!(config.struts.right.to_px(1000, None), 50);
    assert_eq!(ScrollingLayoutConfig::default().struts.right.amount, 0.);
  }

  #[test]
  fn overview_layouts_default_to_the_expose_alone() {
    let config = OverviewConfig::default();
    let names = config
      .layouts
      .0
      .iter()
      .map(|named| named.name.as_str())
      .collect::<Vec<_>>();

    assert_eq!(names, ["expose"]);
    assert_eq!(config.layout_mode(None).map(|mode| mode.index), Some(0));
    assert!(config.layout_mode(Some("stack")).is_none());
    assert_eq!(config.problem(), None);
  }

  #[test]
  fn overview_layouts_keep_their_written_order_and_settings() {
    // Read from text, as `json!` sorts a map's keys.
    let config = serde_json::from_str::<OverviewConfig>(
      r#"{
        "layout": "mine",
        "layouts": {
          "zz": null,
          "mine": {
            "workspaces": "left",
            "windows": "normal",
            "workspace_size": "large"
          },
          "list": { "workspaces": "horizontal", "windows": "normal" }
        }
      }"#,
    )
    .expect("parses");
    let names = config
      .layouts
      .0
      .iter()
      .map(|named| named.name.as_str())
      .collect::<Vec<_>>();

    assert_eq!(names, ["zz", "mine", "list"]);
    assert_eq!(config.layouts.0[0].layout, OverviewLayout::default());
    let mine = config.layout_mode(None).expect("named layout");
    assert_eq!(mine.index, 1);
    assert_eq!(mine.layout.workspaces, OverviewWorkspaces::Left);
    assert_eq!(mine.layout.workspace_size, OverviewWorkspaceSize::Large);
    assert!(config.layouts.0[2].layout.workspaces.is_list());
    assert_eq!(config.problem(), None);
  }

  #[test]
  fn overview_settings_naming_no_layout_are_problems() {
    let problem = |layouts: serde_json::Value, layout: &str| {
      serde_json::from_value::<OverviewConfig>(serde_json::json!({
        "layout": layout,
        "layouts": layouts,
      }))
      .expect("parses")
      .problem()
    };

    // Every setting goes with every other: e.g. spread windows in a list.
    assert_eq!(
      problem(
        serde_json::json!({
          "a": { "workspaces": "vertical", "open_style": "cascade" },
        }),
        "a"
      ),
      None
    );
    assert!(problem(serde_json::json!({ "a": null }), "b")
      .is_some_and(|problem| problem.contains("'b'")));
    assert!(problem(serde_json::json!({}), "a").is_some());
  }

  #[test]
  fn overview_engine_reads_its_names_and_defaults_to_classic() {
    let engine = |value: &str| {
      serde_json::from_value::<OverviewConfig>(
        serde_json::json!({ "engine": value }),
      )
      .map(|config| config.engine)
      .ok()
    };

    assert_eq!(engine("classic"), Some(OverviewEngine::Classic));
    assert_eq!(engine("v2"), Some(OverviewEngine::V2));
    assert_eq!(engine("v3"), None);
    assert_eq!(OverviewConfig::default().engine, OverviewEngine::Classic);
  }

  #[test]
  fn overview_zoom_and_switch_styles_read_their_names() {
    let config =
      serde_json::from_value::<OverviewConfig>(serde_json::json!({
        "animation": {
          "style": "fade",
          "easing": "spring(1.0, 600, 0.001)",
          "switch": "miniature",
        },
      }))
      .expect("parses");

    assert_eq!(config.animation.style, OverviewZoomStyle::Fade);
    assert_eq!(config.animation.switch, OverviewSwitchStyle::Miniature);
    assert!(matches!(config.animation.easing, EasingFunction::Spring(_)));
    // The rest of the group keeps its defaults.
    assert_eq!(config.animation.open_ms, 280);

    assert_eq!(
      easing("snappy").ok(),
      Some(EasingFunction::CubicBezier(0.16, 1.0, 0.3, 1.0))
    );

    // As the docs write the default.
    assert_eq!(
      easing("spring(1, 1200)").ok(),
      Some(OverviewConfig::default().animation.easing)
    );

    let defaults = OverviewConfig::default();
    assert_eq!(defaults.animation.style, OverviewZoomStyle::Zoom);
    assert_eq!(defaults.animation.switch, OverviewSwitchStyle::Slide);
  }

  #[test]
  fn overview_groups_read_partial_settings_and_keep_their_defaults() {
    let config =
      serde_json::from_value::<OverviewConfig>(serde_json::json!({
        "hot_corner": { "corner": "top_left" },
        "wallpaper": { "style": "blurred", "blur": 12, "padding": 8 },
        "look": { "colors": { "card": "#ff0000ff" } },
      }))
      .expect("parses");

    assert_eq!(config.hot_corner.corner, HotCorner::TopLeft);
    assert_eq!(config.hot_corner.delay_ms, 300);
    assert_eq!(config.wallpaper.style, OverviewWallpaperStyle::Blurred);
    assert!((config.wallpaper.blur - 12.0).abs() < f32::EPSILON);
    assert!((config.wallpaper.padding - 8.0).abs() < f32::EPSILON);
    assert_eq!(config.wallpaper.tint, rgba(0x0000_0066));
    assert_eq!(config.look.colors.card, rgba(0xff00_00ff));
    assert_eq!(config.look.colors.text, rgba(0xf2f2_f5ff));

    let defaults = OverviewConfig::default();
    assert_eq!(defaults.wallpaper.style, OverviewWallpaperStyle::Framed);
    assert!((defaults.look.corner_radius - 14.0).abs() < f32::EPSILON);
    assert_eq!(defaults.look.font_family, "Segoe UI Variable Text");
  }

  #[test]
  fn overview_sizes_and_motion_read_and_default_to_the_proposed_values() {
    let parse = |value: serde_json::Value| {
      serde_json::from_value::<OverviewConfig>(value)
    };
    let config = parse(serde_json::json!({
      "animation": {
        "chrome_from": 0.6,
        "open_easing": "spring(0.85, 520, 0.0001)",
      },
    }))
    .expect("parses");

    assert!((config.animation.clamped_chrome_from() - 0.6).abs() < 1e-6);
    assert!(matches!(
      config.animation.open_easing(),
      EasingFunction::Spring(spring) if (spring.stiffness - 520.).abs() < 1e-3
    ));
    assert_eq!(
      config.animation.easing,
      easing("spring(1, 1200)").expect("parses"),
      "the close keeps its own"
    );

    // Out of range is held to the range.
    let wild = parse(serde_json::json!({
      "animation": { "chrome_from": 2 },
    }))
    .expect("parses");
    assert!((wild.animation.clamped_chrome_from() - 0.95).abs() < 1e-6);

    // Not a value of their kind at all is an error.
    assert!(parse(
      serde_json::json!({ "animation": { "chrome_from": [] } })
    )
    .is_err());
    assert!(parse(
      serde_json::json!({ "animation": { "open_easing": "nope" } })
    )
    .is_err());

    let defaults = OverviewConfig::default();
    assert!((defaults.wallpaper.padding - 16.0).abs() < 1e-6);
    assert!((defaults.animation.clamped_chrome_from() - 0.3).abs() < 1e-6);
    assert_eq!(
      defaults.animation.open_easing(),
      &easing("spring(1, 1400)").expect("parses"),
      "as the docs write it"
    );
    assert!((defaults.effects.window_lift - 0.04).abs() < 1e-6);
    assert!((defaults.effects.dim - 0.12).abs() < 1e-6);
    assert_eq!(defaults.effects.stagger_ms, 0);

    // Unset, the open takes the close's pace.
    let unset = parse(serde_json::json!({
      "animation": { "open_easing": null },
    }))
    .expect("parses");
    assert_eq!(unset.animation.open_easing(), &unset.animation.easing);
  }

  #[test]
  fn overview_search_motion_reads_and_defaults_to_a_switch() {
    let parse = |value: serde_json::Value| {
      serde_json::from_value::<OverviewConfig>(value)
    };

    let defaults = OverviewConfig::default();
    assert_eq!(defaults.animation.search_easing, None);
    assert_eq!(
      defaults.animation.search_ms(),
      defaults.animation.switch_ms
    );

    let config = parse(serde_json::json!({
      "animation": {
        "switch_ms": 300,
        "search_easing": "ease_out_cubic",
        "search_ms": 120,
      },
    }))
    .expect("parses");
    assert_eq!(
      config.animation.search_easing,
      Some(easing("ease_out_cubic").expect("parses"))
    );
    assert_eq!(config.animation.search_ms(), 120);

    let off =
      parse(serde_json::json!({ "animation": { "search_ms": 0 } }))
        .expect("parses");
    assert_eq!(off.animation.search_ms(), 0);

    let follows = parse(serde_json::json!({
      "animation": { "switch_ms": 180, "search_ms": null },
    }))
    .expect("parses");
    assert_eq!(follows.animation.search_ms(), 180);

    assert!(parse(
      serde_json::json!({ "animation": { "search_easing": "nope" } })
    )
    .is_err());
    assert!(parse(
      serde_json::json!({ "animation": { "search_ms": -5 } })
    )
    .is_err());
  }

  /// A layout of `overview.layouts`, as written.
  fn parse_layout(
    value: serde_json::Value,
  ) -> Result<OverviewLayout, serde_json::Error> {
    serde_json::from_value(value)
  }

  #[test]
  fn overview_layout_placement_reads_and_defaults_to_a_slim_top_row() {
    use wm_platform::{
      OverviewRowSide, OverviewWindows, OverviewWorkspaceRow,
    };

    let left = parse_layout(serde_json::json!({
      "workspaces": "left",
      "windows": "normal",
      "workspace_size": "large",
      "margin": 24,
    }))
    .expect("parses");
    assert_eq!(
      left.row(),
      (OverviewWorkspaceRow::Shown, OverviewRowSide::Left)
    );
    assert_eq!(left.windows, OverviewWindows::Normal);
    assert!((left.clamped_margin() - 24.0).abs() < 1e-6);

    let hidden =
      parse_layout(serde_json::json!({ "workspaces": "hidden" }))
        .expect("parses");
    assert_eq!(hidden.row().0, OverviewWorkspaceRow::Hidden);

    let wild =
      parse_layout(serde_json::json!({ "margin": 500 })).expect("parses");
    assert!((wild.clamped_margin() - 120.0).abs() < 1e-6);

    for bad in [
      serde_json::json!({ "workspaces": "middle" }),
      serde_json::json!({ "windows": "stacked" }),
      serde_json::json!({ "workspace_size": "compact" }),
      serde_json::json!({ "margin": "wide" }),
    ] {
      assert!(parse_layout(bad.clone()).is_err(), "{bad}");
    }

    let defaults = OverviewLayout::default();
    assert_eq!(
      defaults.row(),
      (OverviewWorkspaceRow::Compact, OverviewRowSide::Top)
    );
    assert_eq!(defaults.windows, OverviewWindows::Spread);
    assert!((defaults.clamped_margin() - 32.0).abs() < 1e-6);
    assert!(
      (OverviewLayout::activities().clamped_margin() - 48.0).abs() < 1e-6
    );
  }

  #[test]
  fn overview_spread_windows_read_and_keep_todays_defaults() {
    use wm_platform::{
      OverviewExposeArrange, OverviewExposeHints, OverviewExposeMinimized,
      OverviewExposeSearch, OverviewExposeSearchScope,
      OverviewExposeTitles, OverviewPeekKey,
    };

    let layout = parse_layout(serde_json::json!({
      "arrange": "rows",
      "window_gap": 30,
      "max_size": 0.8,
      "grow_small_windows": 0.35,
      "rows_below": 0.5,
      "window_titles": "always",
      "app_icons": true,
      "minimized_windows": "shelf",
      "search_style": "shelf",
      "search_scope": "all",
      "letter_hints": "alt",
      "enlarge_key": "ctrl",
      "pick_on_release": true,
    }))
    .expect("parses");
    assert_eq!(layout.arrange, OverviewExposeArrange::Rows);
    assert!((layout.window_gap - 30.0).abs() < 1e-6);
    assert!((layout.clamped_max_size() - 0.8).abs() < 1e-6);
    assert!((layout.clamped_grow_small_windows() - 0.35).abs() < 1e-6);
    assert!((layout.clamped_rows_below() - 0.5).abs() < 1e-6);
    assert_eq!(layout.window_titles, OverviewExposeTitles::Always);
    assert!(layout.app_icons);
    assert_eq!(layout.minimized_windows, OverviewExposeMinimized::Shelf);
    assert_eq!(layout.search_style, OverviewExposeSearch::Shelf);
    assert_eq!(layout.search_scope, OverviewExposeSearchScope::All);
    assert_eq!(layout.letter_hints, OverviewExposeHints::Alt);
    assert_eq!(layout.enlarge_key, OverviewPeekKey::Ctrl);
    assert!(layout.pick_on_release);

    // Out of range is held to the range.
    let wild = parse_layout(serde_json::json!({
      "max_size": 3,
      "grow_small_windows": 2,
      "rows_below": 3,
    }))
    .expect("parses");
    assert!((wild.clamped_max_size() - 1.0).abs() < 1e-6);
    assert!((wild.clamped_grow_small_windows() - 0.6).abs() < 1e-6);
    assert!((wild.clamped_rows_below() - 0.7).abs() < 1e-6);

    for bad in [
      serde_json::json!({ "arrange": "spiral" }),
      serde_json::json!({ "window_titles": "never" }),
      serde_json::json!({ "app_icons": "yes" }),
      serde_json::json!({ "minimized_windows": "hidden" }),
      serde_json::json!({ "search_style": "hide" }),
      serde_json::json!({ "letter_hints": "ctrl" }),
      serde_json::json!({ "enlarge_key": "space" }),
      serde_json::json!({ "rows_below": "half" }),
    ] {
      assert!(parse_layout(bad.clone()).is_err(), "{bad}");
    }

    let defaults = OverviewLayout::default();
    assert_eq!(defaults.arrange, OverviewExposeArrange::Cluster);
    assert!((defaults.window_gap - 24.0).abs() < 1e-6);
    assert!((defaults.clamped_max_size() - 0.94).abs() < 1e-6);
    assert!(defaults.clamped_grow_small_windows().abs() < 1e-6);
    assert!(defaults.clamped_rows_below().abs() < 1e-6);
    assert_eq!(defaults.window_titles, OverviewExposeTitles::Hover);
    assert!(!defaults.app_icons);
    assert_eq!(
      defaults.minimized_windows,
      OverviewExposeMinimized::Inline
    );
    assert_eq!(defaults.search_style, OverviewExposeSearch::Spread);
    assert_eq!(
      defaults.search_scope,
      OverviewExposeSearchScope::Workspace
    );
    assert_eq!(defaults.letter_hints, OverviewExposeHints::Off);
    assert_eq!(defaults.enlarge_key, OverviewPeekKey::None);
    assert!(!defaults.pick_on_release);
  }

  #[test]
  fn overview_workspace_lists_read_and_keep_todays_defaults() {
    use wm_platform::{
      OverviewOpenStyle, OverviewStackDirection, OverviewStackNames,
    };

    let list = parse_layout(serde_json::json!({
      "workspaces": "horizontal",
      "windows": "normal",
      "zoom": 0.8,
      "workspace_gap": 40,
      "workspace_names": "below",
      "unselected_opacity": 0.6,
      "unselected_scale": 0.94,
      "open_style": "cascade",
    }))
    .expect("parses");
    assert_eq!(
      list.workspaces.direction(),
      OverviewStackDirection::Horizontal
    );
    assert!((list.clamped_zoom() - 0.8).abs() < 1e-6);
    assert!((list.clamped_workspace_gap() - 40.0).abs() < 1e-6);
    assert_eq!(list.workspace_names, OverviewStackNames::Below);
    assert!((list.clamped_unselected_opacity() - 0.6).abs() < 1e-6);
    assert!((list.clamped_unselected_scale() - 0.94).abs() < 1e-6);
    assert_eq!(list.open_style, OverviewOpenStyle::Cascade);
    assert_eq!(
      list.zoom_style(OverviewZoomStyle::Fade),
      (OverviewZoomStyle::Zoom, true)
    );

    // Out of range is held to the range.
    let wild = parse_layout(serde_json::json!({
      "zoom": 5,
      "workspace_gap": 999,
      "unselected_opacity": 0,
      "unselected_scale": 2,
    }))
    .expect("parses");
    assert!((wild.clamped_zoom() - 0.9).abs() < 1e-6);
    assert!((wild.clamped_workspace_gap() - 200.0).abs() < 1e-6);
    assert!((wild.clamped_unselected_opacity() - 0.2).abs() < 1e-6);
    assert!((wild.clamped_unselected_scale() - 1.0).abs() < 1e-6);

    for bad in [
      serde_json::json!({ "workspace_names": "inside" }),
      serde_json::json!({ "open_style": "spin" }),
      serde_json::json!({ "workspace_gap": "wide" }),
    ] {
      assert!(parse_layout(bad.clone()).is_err(), "{bad}");
    }

    let defaults = OverviewLayout::stack();
    assert_eq!(
      defaults.workspaces.direction(),
      OverviewStackDirection::Vertical
    );
    assert!((defaults.clamped_zoom() - 0.5).abs() < 1e-6);
    assert!((defaults.clamped_workspace_gap() - 28.0).abs() < 1e-6);
    assert_eq!(defaults.workspace_names, OverviewStackNames::Beside);
    assert!((defaults.clamped_unselected_opacity() - 1.0).abs() < 1e-6);
    assert!((defaults.clamped_unselected_scale() - 1.0).abs() < 1e-6);
    assert_eq!(defaults.open_style, OverviewOpenStyle::Inherit);
  }

  #[test]
  fn overview_window_highlight_reads_partial_settings() {
    let config =
      serde_json::from_value::<OverviewConfig>(serde_json::json!({
        "look": { "window_highlight": { "style": "glow", "width": 6 } },
      }))
      .expect("parses");

    let highlight = config.look.window_highlight;
    assert_eq!(highlight.style, OverviewWindowHighlightStyle::Glow);
    assert!((highlight.width - 6.0).abs() < f32::EPSILON);
    assert!(highlight.gap.abs() < f32::EPSILON);

    let none =
      serde_json::from_value::<OverviewConfig>(serde_json::json!({
        "look": { "window_highlight": { "style": "none" } },
      }))
      .expect("parses");
    assert_eq!(
      none.look.window_highlight.style,
      OverviewWindowHighlightStyle::None
    );
  }

  #[test]
  fn particle_effects_read_none_one_or_several_names() {
    let effects = |value: serde_json::Value| {
      serde_json::from_value::<ParticlesConfig>(
        serde_json::json!({ "on_close": value }),
      )
      .map(|config| config.on_close.iter().collect::<Vec<_>>())
      .ok()
    };

    assert_eq!(effects("none".into()), Some(vec![]));
    assert_eq!(effects("dust".into()), Some(vec![ParticleStyle::Dust]));
    assert_eq!(
      effects(serde_json::json!(["glints", "confetti"])),
      Some(vec![ParticleStyle::Confetti, ParticleStyle::Glints])
    );
    assert_eq!(effects(serde_json::json!([])), Some(vec![]));
    assert_eq!(effects("fireworks".into()), None);
    assert_eq!(effects(serde_json::json!(["sparks", "none"])), None);

    let written = serde_json::to_value(OverviewEffects::default())
      .expect("effects should serialize");
    let read = serde_json::from_value::<OverviewEffects>(written)
      .expect("serialized effects should read back");
    assert_eq!(read, OverviewEffects::default());
  }

  /// `to_overlay_params` must map every field through to the resulting
  /// `BackdropOverlayParams` unchanged (plus the two parameters passed in
  /// separately, since neither is stored on `BackdropEffectConfig`
  /// itself), since every `BackdropOverlayParams` call site now depends on
  /// this method rather than hand-writing the struct literal.
  #[test]
  fn to_overlay_params_maps_all_fields() {
    let config = BackdropEffectConfig {
      blur_amount: 42.0,
      opacity: 0.5,
      saturation: 1.5,
      exposure: -0.5,
      contrast: 0.25,
      highlights: -0.6,
      shadows: 0.3,
      vignette: 0.4,
      grain: 0.1,
      parallax: 0.8,
      ..BackdropEffectConfig::default()
    };

    let tint = Color::from_abgr(0xAABB_CCDD);
    let params = config.to_overlay_params(tint, 12.0);

    assert_eq!(params.tint, tint);
    assert_eq!(params.blur_amount, 42.0);
    assert_eq!(params.corner_radius, 12.0);
    assert_eq!(params.opacity, 0.5);
    assert_eq!(params.saturation, 1.5);
    assert_eq!(params.exposure, -0.5);
    assert_eq!(params.contrast, 0.25);
    assert_eq!(params.highlights, -0.6);
    assert_eq!(params.shadows, 0.3);
    assert_eq!(params.vignette, 0.4);
    assert_eq!(params.grain, 0.1);
    assert_eq!(params.parallax, 0.8);
  }

  fn gaps(inner_gap: &str) -> GapsConfig {
    GapsConfig {
      inner_gap: LengthValue::from_str(inner_gap).expect("valid length"),
      ..GapsConfig::default()
    }
  }

  fn glow(reach: i32) -> BorderGlowConfig {
    BorderGlowConfig {
      enabled: true,
      reach: LengthValue::from_px(reach),
      opacity: 0.5,
    }
  }

  #[test]
  fn border_glow_stays_within_the_inner_gap() {
    // 20px gap, less both windows' 2px borders.
    assert_eq!(glow(30).to_border_glow(2.0, 0, &gaps("20px")).reach, 16.0);
    assert_eq!(glow(8).to_border_glow(2.0, 0, &gaps("20px")).reach, 8.0);
    assert_eq!(glow(8).to_border_glow(2.0, 0, &gaps("3px")).reach, 0.0);
    assert_eq!(glow(8).to_border_glow(2.0, 0, &gaps("5%")).reach, 0.0);

    // Borders within the reserved space leave the whole gap.
    assert_eq!(glow(30).to_border_glow(2.0, 2, &gaps("20px")).reach, 20.0);
    // A thinner border than the inset leaves room in its own space, up
    // to a neighbor's border as wide as the inset.
    assert_eq!(glow(30).to_border_glow(1.0, 2, &gaps("20px")).reach, 21.0);

    let off = BorderGlowConfig {
      enabled: false,
      ..glow(8)
    };
    assert_eq!(
      off.to_border_glow(2.0, 0, &gaps("20px")),
      BorderGlow::default()
    );
  }

  #[test]
  fn border_params_carry_rim_and_glow() {
    let config = BorderEffectConfig {
      rim: 1.5,
      glow: glow(6),
      ..BorderEffectConfig::default()
    };

    let params =
      config.to_overlay_params(Color::from_abgr(0), 0.0, 0, &gaps("20px"));
    assert_eq!(params.rim, 1.0);
    assert_eq!(params.glow.reach, 6.0);
    assert_eq!(params.glow.opacity, 0.5);
  }

  /// The overlap tucks under the window without moving the ring's outer
  /// edge or the room reserved for it.
  #[test]
  fn border_overlap_leaves_the_outer_edge() {
    let params = BorderEffectConfig::default().to_overlay_params(
      Color::from_abgr(0),
      8.0,
      0,
      &gaps("20px"),
    );
    assert_eq!(params.overlap, 1.0);
    assert_eq!(params.width, 2.0);
    assert_eq!(params.corner_radius, 10.0);
    assert_eq!(params.outset(), 2.0);

    let negative = BorderEffectConfig {
      overlap: LengthValue::from_px(-3),
      ..BorderEffectConfig::default()
    };
    let params = negative.to_overlay_params(
      Color::from_abgr(0),
      8.0,
      0,
      &gaps("20px"),
    );
    assert_eq!(params.overlap, 0.0);
  }

  /// The owner's style: a glow on the focused window only.
  #[test]
  fn border_reserve_is_the_farthest_set_with_a_border() {
    let border = |width: i32, glow: Option<i32>| BorderEffectConfig {
      enabled: true,
      width: LengthValue::from_px(width),
      glow: glow.map_or_else(BorderGlowConfig::default, self::glow),
      ..BorderEffectConfig::default()
    };
    let effects = |focused, other, urgent: Option<BorderEffectConfig>| {
      WindowEffectsConfig {
        focused_window: WindowEffectConfig {
          border: focused,
          ..WindowEffectConfig::default()
        },
        other_windows: WindowEffectConfig {
          border: other,
          ..WindowEffectConfig::default()
        },
        urgent_window: urgent.map(|border| WindowEffectConfig {
          border,
          ..WindowEffectConfig::default()
        }),
        reserve_border_space: false,
        ..WindowEffectsConfig::default()
      }
    };

    let gaps = gaps("20px");
    assert_eq!(
      effects(border(2, Some(10)), border(2, None), None)
        .border_reserve(&gaps),
      12.0
    );
    // A blend from the urgent set draws its glow at a width up to 4.
    assert_eq!(
      effects(border(2, None), border(4, None), Some(border(3, Some(8))))
        .border_reserve(&gaps),
      12.0
    );

    // Clamped to the gap like the glow it takes in.
    assert_eq!(
      effects(border(2, Some(30)), border(2, None), None)
        .border_reserve(&gaps),
      18.0
    );
    assert_eq!(
      effects(
        BorderEffectConfig::default(),
        BorderEffectConfig::default(),
        None
      )
      .border_reserve(&gaps),
      0.0
    );
  }

  #[test]
  fn border_inset_is_the_widest_border_on() {
    let border = |enabled: bool, width: i32| WindowEffectConfig {
      border: BorderEffectConfig {
        enabled,
        width: LengthValue::from_px(width),
        ..BorderEffectConfig::default()
      },
      ..WindowEffectConfig::default()
    };
    let effects = WindowEffectsConfig {
      focused_window: border(true, 1),
      other_windows: border(true, 3),
      urgent_window: Some(border(false, 8)),
      ..WindowEffectsConfig::default()
    };
    assert_eq!(effects.border_inset(), 3);

    // With reserved space, a glow may fill the whole gap.
    let glowing = WindowEffectsConfig {
      focused_window: WindowEffectConfig {
        border: BorderEffectConfig {
          glow: glow(30),
          ..border(true, 3).border
        },
        ..WindowEffectConfig::default()
      },
      ..effects.clone()
    };
    assert_eq!(glowing.border_reserve(&gaps("20px")), 23.0);

    let unreserved = WindowEffectsConfig {
      reserve_border_space: false,
      ..effects
    };
    assert_eq!(unreserved.border_inset(), 0);
    assert_eq!(WindowEffectsConfig::default().border_inset(), 0);
  }

  /// `overlay_tint` doubles as the "does this window get a
  /// `NativeBackdropOverlay`?" predicate, so it must resolve a tint
  /// whenever the effect is enabled and none at all while it is disabled.
  #[test]
  fn overlay_tint_tracks_enabled() {
    let enabled = BackdropEffectConfig {
      enabled: true,
      ..BackdropEffectConfig::default()
    };
    assert!(enabled.overlay_tint().is_some());

    let disabled = BackdropEffectConfig {
      enabled: false,
      ..BackdropEffectConfig::default()
    };
    assert!(disabled.overlay_tint().is_none());
  }

  /// With no explicit tint, the fallback is near-transparent black.
  #[test]
  fn overlay_tint_defaults_to_near_transparent_black() {
    let config = BackdropEffectConfig {
      enabled: true,
      tint: None,
      ..BackdropEffectConfig::default()
    };

    assert_eq!(
      config.overlay_tint(),
      Some(Color {
        r: 0,
        g: 0,
        b: 0,
        a: 1
      })
    );
  }

  /// Whether two curves are the same, up to float rounding.
  fn near(a: &EasingFunction, b: &EasingFunction) -> bool {
    match (a, b) {
      (
        EasingFunction::CubicBezier(a1, a2, a3, a4),
        EasingFunction::CubicBezier(b1, b2, b3, b4),
      ) => [a1 - b1, a2 - b2, a3 - b3, a4 - b4]
        .iter()
        .all(|d| d.abs() < 1e-6),
      _ => a == b,
    }
  }

  /// A bezier's control points mirror through the curve's centre, so
  /// `ease_in_cubic` restores as `ease_out_cubic`; springs stay as they
  /// are.
  #[test]
  fn time_reversal_mirrors_beziers_and_keeps_springs() {
    let parse = |name: &str| {
      serde_json::from_value::<EasingFunction>(serde_json::json!(name))
        .expect("easing should parse")
    };
    assert!(near(
      &parse("ease_in_cubic").time_reversed(),
      &parse("ease_out_cubic")
    ));
    assert!(near(&parse("ease_in").time_reversed(), &parse("ease_out")));
    for symmetric in ["linear", "ease_in_out", "ease_in_out_cubic"] {
      let easing = parse(symmetric);
      assert!(near(&easing.time_reversed(), &easing), "{symmetric}");
    }
    assert!(near(
      &EasingFunction::CubicBezier(0.2, -0.5, 0.6, 1.3).time_reversed(),
      &EasingFunction::CubicBezier(0.4, -0.3, 0.8, 1.5)
    ));

    for easing in [
      EasingFunction::EaseOutSpring,
      EasingFunction::Spring(SpringParams::default()),
    ] {
      assert_eq!(easing.time_reversed(), easing);
    }
  }

  /// Reversed twice, every curve is the one it started as.
  #[test]
  fn time_reversal_twice_gives_the_curve_back() {
    for easing in [
      EasingFunction::CubicBezier(0.32, 0.0, 0.67, 0.0),
      EasingFunction::CubicBezier(0.16, 1.0, 0.3, 1.0),
      EasingFunction::CubicBezier(0.2, -0.5, 0.6, 1.3),
      EasingFunction::EaseOutSpring,
      EasingFunction::Spring(SpringParams::default()),
    ] {
      let twice = easing.time_reversed().time_reversed();
      assert!(near(&twice, &easing), "{easing:?}");
    }
  }
}

#[cfg(test)]
mod corner_radius_tests {
  use wm_platform::{CornerStyle, LengthValue};

  use super::{CornerEffectConfig, WindowEffectConfig};

  fn with_radius(px: i32) -> WindowEffectConfig {
    WindowEffectConfig {
      corner_radius: Some(LengthValue::from_px(px)),
      ..WindowEffectConfig::default()
    }
  }

  /// `corner_radius` snaps the *window* to the nearest preset Windows
  /// exposes, since `DWMWA_WINDOW_CORNER_PREFERENCE` takes no free radius.
  #[test]
  fn radius_snaps_window_to_nearest_preset() {
    assert_eq!(
      with_radius(0).resolved_corner_style(1.0),
      CornerStyle::Square
    );
    assert_eq!(
      with_radius(2).resolved_corner_style(1.0),
      CornerStyle::SmallRounded
    );
    assert_eq!(
      with_radius(40).resolved_corner_style(1.0),
      CornerStyle::Rounded
    );
  }

  /// Overlays follow the configured radius exactly rather than the snapped
  /// preset's, so a ring can be rounder than the presets allow.
  #[test]
  fn overlays_follow_exact_radius() {
    assert!(
      (with_radius(40).window_corner_radius_px(1.0) - 40.0).abs() < 1e-3
    );
    assert!(
      (with_radius(0).window_corner_radius_px(1.0) - 0.0).abs() < 1e-3
    );
  }

  /// Windows scales its preset radii with the monitor's DPI, so the
  /// overlays do too; a configured radius is physical pixels already.
  #[test]
  fn preset_radius_scales_with_dpi() {
    let rounded = WindowEffectConfig {
      corner_style: CornerEffectConfig {
        enabled: true,
        style: CornerStyle::Rounded,
      },
      ..WindowEffectConfig::default()
    };
    assert!((rounded.window_corner_radius_px(1.5) - 12.0).abs() < 1e-3);
    assert!((rounded.window_corner_radius_px(2.0) - 16.0).abs() < 1e-3);
    assert!(
      (with_radius(8).window_corner_radius_px(1.5) - 8.0).abs() < 1e-3
    );
  }

  /// The snap compares against the presets as large as they are drawn.
  #[test]
  fn snap_threshold_scales_with_dpi() {
    assert_eq!(
      with_radius(5).resolved_corner_style(1.0),
      CornerStyle::Rounded
    );
    assert_eq!(
      with_radius(5).resolved_corner_style(1.5),
      CornerStyle::SmallRounded
    );
  }

  /// With `corner_radius` unset the older `corner_style` block still
  /// decides, so existing configs keep working unchanged.
  #[test]
  fn falls_back_to_corner_style_when_unset() {
    let mut config = WindowEffectConfig::default();
    assert_eq!(config.resolved_corner_style(1.0), CornerStyle::Default);

    config.corner_style = CornerEffectConfig {
      enabled: true,
      style: CornerStyle::Square,
    };
    assert_eq!(config.resolved_corner_style(1.0), CornerStyle::Square);
  }
}
