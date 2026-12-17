use std::sync::{
  atomic::{AtomicU64, Ordering},
  Arc,
};

use serde::{Deserialize, Serialize};

use crate::{
  overview::{
    layout::{MAX_BOUNCE, SETTLED_DECAY},
    settings::{OverviewSettings, OverviewSettingsAction},
  },
  BorderOverlayParams, Color, ParticleEffects, ParticleLook, Point, Rect,
  TabFrame,
};

/// What the window overview shows, sent by the WM as a whole.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewFrame {
  /// A screen per monitor, in the order the arrows go through them.
  pub screens: Vec<OverviewScreen>,

  /// Workspaces named "1" to "10" without a card that digit keys can
  /// still go to: inactive ones from the config.
  pub digit_workspaces: Vec<String>,

  /// Handle of the focused window, if any.
  pub focused_window: Option<isize>,

  /// Name of the focused workspace, if any.
  pub focused_workspace: Option<String>,

  pub style: OverviewStyle,

  /// The settings panel's contents, while it is open.
  pub settings: Option<Arc<OverviewSettings>>,
}

/// The overview of one monitor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverviewScreen {
  /// The WM's ID of the monitor, which actions picked on it carry.
  pub id: u128,

  /// Working area of the monitor: where its workspaces lay out their
  /// windows, which the workspaces' cards show.
  pub rect: Rect,

  /// Bounds of the monitor, all of which the overview covers, the space
  /// reserved by app bars or the taskbar included.
  pub bounds: Rect,

  pub scale_factor: f32,

  /// The focused monitor, where the keyboard starts.
  pub is_focused: bool,

  /// The monitor's workspaces, in order, then the special workspace,
  /// wherever it is.
  pub workspaces: Vec<OverviewWorkspace>,
}

/// A workspace shown as a card in the overview.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverviewWorkspace {
  /// Name to address it by.
  pub name: String,

  /// Name shown on its card.
  pub label: String,

  /// Displayed on its screen's monitor: the overview zooms out of it on
  /// open, and back into it when closed without a pick there.
  pub is_displayed: bool,

  /// Not active yet: shown as a "+" card, and picking it or dropping a
  /// window on it activates (or creates) the workspace.
  pub is_new: bool,

  /// The special workspace: shown on every monitor's overview, set apart
  /// after the others, and reached with `Alt` + `-`.
  pub is_special: bool,

  /// Area its card shows, in physical pixels: the monitor's working area,
  /// widened to the whole strip of a scrolling workspace.
  pub content_rect: Rect,

  /// Tiling windows in layout order, then the rest, which are drawn above
  /// them.
  pub windows: Vec<OverviewWindow>,

  /// Tab bars of its stacks, as the stacks' own bars draw them.
  pub tab_bars: Vec<TabFrame>,
}

impl OverviewWorkspace {
  /// Its window `hwnd`, if it has it.
  #[must_use]
  pub fn window(&self, hwnd: isize) -> Option<&OverviewWindow> {
    self.windows.iter().find(|window| window.hwnd == hwnd)
  }
}

/// How much of a window its workspace's view shows, which only a
/// scrolling layout cuts short.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewOnScreen {
  /// All of it.
  #[default]
  Whole,

  /// Part of it: its column runs off the workspace's edge, and its window
  /// with it.
  Cut,

  /// Part of it, drawn by a peek: the rest would reach onto another
  /// monitor, so the WM keeps its real window elsewhere, and only its
  /// `rect` says where it shows.
  Peeked,

  /// None of it: its column is scrolled out of view. It shows on its
  /// card, but the zoom fades it in and out, with nowhere on screen to
  /// move it from.
  Off,
}

/// A window shown in the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewWindow {
  /// Handle of the window, whose live thumbnail is shown.
  pub hwnd: isize,

  pub title: String,
  pub process_name: String,

  /// Where the layout puts it, in physical pixels; off screen for a
  /// column scrolled out of view.
  pub rect: Rect,

  /// Tiling: it never overlaps another tiling window, so which of them
  /// is drawn over which doesn't matter.
  pub is_tiling: bool,

  pub is_minimized: bool,

  /// A tab of a stack other than its shown one: it has no preview of its
  /// own, and shows as a tab in its stack's tab bar.
  pub is_hidden_tab: bool,

  /// How much of it its workspace's view shows.
  pub on_screen: OverviewOnScreen,

  /// Opacity its `transparency` effect gives it, from 0 to 255; DWM's
  /// thumbnails of it don't carry it.
  pub opacity: u8,

  /// Its backdrop and border, bottom to top, which show under its preview
  /// as the WM stacks them under the window.
  pub overlays: Vec<OverviewOverlay>,

  /// The border the WM gives it, if any, which the overview draws itself
  /// where `overlays` has none on screen to show, e.g. on a workspace not
  /// displayed.
  pub border: Option<BorderOverlayParams>,
}

impl OverviewWindow {
  /// Its title, or its process name when it has none.
  #[must_use]
  pub fn display_title(&self) -> String {
    if self.title.is_empty() {
      self.process_name.clone()
    } else {
      self.title.clone()
    }
  }
}

/// A window's backdrop or border, as the WM draws it around and behind
/// the window, shown with the window's preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverviewOverlay {
  /// Handle of the overlay's window, whose live thumbnail is shown.
  pub hwnd: isize,

  pub kind: OverviewOverlayKind,

  /// How far it reaches past the window's visible frame on each side
  /// (left, top, right, bottom), in physical pixels.
  pub outset: [i32; 4],

  /// Whether the WM shows it now: it keeps one it hides, e.g. a border
  /// only the focused window has, so focus moving shows and hides
  /// overlays the overview already has thumbnails of.
  pub is_shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewOverlayKind {
  Backdrop,
  Border,
}

/// Look of the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewStyle {
  /// What shows behind the cards.
  pub wallpaper: OverviewWallpaper,

  /// Selection and highlights.
  pub accent: Color,

  /// Card background.
  pub card: Color,

  /// Corner radius of a card and of the framed wallpaper's panel, and at
  /// most of the windows drawn on them, in logical pixels.
  pub corner_radius: f32,

  /// Hovered card background, and behind a window with no preview.
  pub surface: Color,

  /// Strip under a window's title.
  pub caption: Color,

  pub text: Color,
  pub subtext: Color,

  /// What matched, in the search box's list.
  pub search: Color,

  pub font_family: String,

  /// How it opens and closes.
  pub zoom_style: OverviewZoomStyle,

  /// Pace of the open, from 0 to 1 over its duration.
  pub open_curve: OverviewCurve,

  /// Pace of the close, from 0 to 1 over its duration.
  pub close_curve: OverviewCurve,

  /// Openness from which names and highlights start to show, from 0 to
  /// 0.95.
  pub chrome_from: f32,

  /// Length of the open; 0 opens instantly.
  pub open_duration_ms: u32,

  /// Length of the close, into the picked workspace; 0 closes instantly.
  pub close_duration_ms: u32,

  /// How the activities change the workspace they show large.
  pub switch_style: OverviewSwitchStyle,

  /// About how long cards and windows take to move to a new selection or
  /// layout; 0 moves them at once.
  pub switch_duration_ms: u32,

  /// How long highlights take to settle onto what they mark next and to
  /// fade, as the shortcut sheet does; 0 snaps them.
  pub highlight_duration_ms: u32,

  /// How far what moves overshoots where it heads before settling, from
  /// 0 (not at all) to 0.8.
  pub bounce: f32,

  /// Pace of what a search moves as its query changes: windows spreading,
  /// growing and fading, and cards dimming.
  pub search_pace: OverviewPace,

  pub effects: OverviewEffects,

  /// How the selected or hovered window is marked.
  pub window_highlight: OverviewWindowHighlight,

  /// The layouts, in the order `Tab` goes through them; never empty.
  pub layouts: Vec<OverviewNamedLayout>,

  /// Whether the search field shows along the bottom; without it, typing
  /// still searches, and `F1` still shows the shortcuts.
  pub search_hint: bool,

  /// How its particle bursts look, as the WM's do.
  pub particles: ParticleLook,

  /// Overview v2's own settings, which the classic overview ignores.
  pub v2: crate::OverviewV2Style,
}

impl OverviewStyle {
  /// Pace of what moves to a new selection or layout.
  #[must_use]
  #[allow(clippy::cast_precision_loss)]
  pub fn switch_pace(&self) -> OverviewSpringPace {
    OverviewSpringPace {
      settle_ms: self.switch_duration_ms as f32,
      bounce: self.bounce,
    }
  }

  /// How `layout` opens and closes, and whether it cascades.
  #[must_use]
  pub fn zoom_style_of(
    &self,
    layout: OverviewLayoutMode,
  ) -> (OverviewZoomStyle, bool) {
    layout.layout.zoom_style(self.zoom_style)
  }

  /// Pace of the close if `is_closing`, else of the open.
  #[must_use]
  pub fn zoom_curve(&self, is_closing: bool) -> &OverviewCurve {
    if is_closing {
      &self.close_curve
    } else {
      &self.open_curve
    }
  }
}

/// Where a layout puts the workspaces.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWorkspaces {
  /// Small previews along that edge (a column on the left or right), the
  /// selected workspace large in the rest of the screen.
  #[default]
  Top,
  Bottom,
  Left,
  Right,

  /// Only the selected workspace, large; the others are still gone
  /// through with the keyboard and the wheel.
  Hidden,

  /// Every workspace at the same size, top to bottom, scrolled through
  /// with the selected one in the middle.
  Vertical,

  /// The same, side by side.
  Horizontal,

  /// Every workspace at the same size in a grid in the middle; a search
  /// lifts the selected one's windows over the whole grid.
  Grid,
}

impl OverviewWorkspaces {
  /// Whether the workspaces scroll past as a list, rather than wait in a
  /// row of previews beside the selected one.
  #[must_use]
  pub fn is_list(self) -> bool {
    matches!(self, Self::Vertical | Self::Horizontal | Self::Grid)
  }

  /// Edge its row of previews sits along; the top for a list, or with
  /// the row hidden.
  #[must_use]
  pub fn side(self) -> OverviewRowSide {
    match self {
      Self::Bottom => OverviewRowSide::Bottom,
      Self::Left => OverviewRowSide::Left,
      Self::Right => OverviewRowSide::Right,
      Self::Top
      | Self::Hidden
      | Self::Vertical
      | Self::Horizontal
      | Self::Grid => OverviewRowSide::Top,
    }
  }

  /// Way a list runs; vertical for a row of previews.
  #[must_use]
  pub fn direction(self) -> OverviewStackDirection {
    if self == Self::Horizontal {
      OverviewStackDirection::Horizontal
    } else {
      OverviewStackDirection::Vertical
    }
  }
}

/// How a layout shows the selected workspace's windows.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWindows {
  /// Spread out side by side at one scale, each tab of its stacks too;
  /// in a list, over the selected workspace's card.
  #[default]
  Spread,

  /// As they are laid out on screen.
  Normal,
}

/// How large a layout's row of previews is.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWorkspaceSize {
  /// A slim strip, as macOS's Spaces bar and Windows' Task View show
  /// their desktops.
  #[default]
  Small,
  Large,
}

/// How much of a scrolling workspace's strip shows large.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewStripView {
  /// What its monitor shows; columns scrolled out of view are left out.
  #[default]
  Visible,

  /// The whole strip, scaled to fit.
  Whole,
}

/// How large a row of previews is, or whether there is one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewWorkspaceRow {
  Shown,
  #[default]
  Compact,
  /// Left out, the scene taking its room.
  Hidden,
}

/// Edge of the screen the row of previews sits along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewRowSide {
  #[default]
  Top,
  /// Over the search line.
  Bottom,
  /// A column, the scene taking the rest of the width.
  Left,
  Right,
}

/// How spread windows are arranged.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeArrange {
  /// One cluster, each window about where it sits on screen.
  #[default]
  Cluster,
  /// Even cells in reading order, each window fit to its cell.
  Grid,
  /// GNOME's rows.
  Rows,
}

/// Which spread windows show their titles.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeTitles {
  /// The picked or hovered one.
  #[default]
  Hover,
  Always,
}

/// How a search shows in a scene.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeSearch {
  /// The matches spread out alone, normal windows too.
  #[default]
  Spread,
  /// Nothing moves; the rest fade where they are.
  Dim,
  /// The rest wait on the shelf; the matches gather in the room, or stay
  /// as laid out above it.
  Shelf,
}

/// Which windows a search gathers in a scene, spreading them.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeSearchScope {
  /// The selected workspace's.
  #[default]
  Workspace,
  /// Every workspace's on the monitor.
  All,
}

/// Whether holding `Alt` shows a letter on each window of a scene.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeHints {
  #[default]
  Off,
  Alt,
}

/// Key held to enlarge the picked window of a scene.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewPeekKey {
  #[default]
  None,
  Ctrl,
}

/// Where a scene shows minimized windows: with the others, which only
/// spread windows do (laid out, they have no place), or on a shelf.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeMinimized {
  /// Arranged with the others.
  #[default]
  Inline,
  /// On a shelf of small previews along the bottom of the room.
  Shelf,
}

/// Way a list of workspaces runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverviewStackDirection {
  #[default]
  Vertical,
  /// Side by side, each as wide as its strip.
  Horizontal,
}

/// Where a list shows each workspace's name.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewStackNames {
  /// Left of it; above it in a horizontal list, where its neighbour is
  /// beside it.
  #[default]
  Beside,
  Above,
  Below,
  Hidden,
}

/// How a layout opens and closes.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewOpenStyle {
  /// As `animation.style` has it.
  #[default]
  Inherit,
  Zoom,
  Fade,
  None,
  /// A zoom, each workspace starting a step after the one nearer the
  /// selected: a list's cards, or the row's previews along an edge.
  Cascade,
}

/// One of the overview's layouts: where the workspaces go, how the
/// selected one's windows show, and the settings of each.
///
/// Settings of what a layout doesn't show are kept but do nothing, e.g.
/// `zoom` with the workspaces on an edge.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewLayout {
  pub workspaces: OverviewWorkspaces,
  pub windows: OverviewWindows,

  /// Space kept free along the screen's edges, in logical pixels, from 8
  /// to 120.
  pub margin: f32,

  pub open_style: OverviewOpenStyle,

  /// Size of the row of previews, with the workspaces on an edge.
  pub workspace_size: OverviewWorkspaceSize,

  /// How much of a scrolling workspace's strip shows large, with normal
  /// windows.
  pub scrolling_strip: OverviewStripView,

  /// How large the selected workspace shows in a list, as a part of the
  /// screen's width, from 0.2 to 0.9.
  pub zoom: f32,

  /// Space between workspaces in a list, in logical pixels, from 0 to
  /// 200.
  pub workspace_gap: f32,

  /// Where a list shows each workspace's name.
  pub workspace_names: OverviewStackNames,

  /// Opacity of a list's workspaces but the selected one, from 0.2 to 1.
  pub unselected_opacity: f32,

  /// Their scale against the selected one, from 0.7 to 1.
  pub unselected_scale: f32,

  /// Columns of a grid of workspaces, from 1 to 12; 0 picks however many
  /// show them largest.
  pub grid_columns: u32,

  pub arrange: OverviewExposeArrange,

  /// Space between spread windows, in logical pixels.
  pub window_gap: f32,

  /// Most of the room's width and height spread windows take, from 0.6
  /// to 1.
  pub max_size: f32,

  /// How much a cluster grows small windows relative to large ones, from
  /// 0 to 0.6.
  pub grow_small_windows: f32,

  /// Window scale, from 0 (never) to 0.7, under which spread windows are
  /// arranged in rows instead.
  pub rows_below: f32,

  pub window_titles: OverviewExposeTitles,

  /// Whether each window of a scene shows its app's icon large in its
  /// middle.
  pub app_icons: bool,

  pub minimized_windows: OverviewExposeMinimized,

  pub search_style: OverviewExposeSearch,

  pub search_scope: OverviewExposeSearchScope,

  pub letter_hints: OverviewExposeHints,

  pub enlarge_key: OverviewPeekKey,

  /// Whether letting go of the modifier of the keybinding that opened it
  /// picks the selected window, once the selection moved.
  pub pick_on_release: bool,
}

impl OverviewLayout {
  /// Spread windows under a slim row of every workspace, as macOS's
  /// Mission Control.
  #[must_use]
  pub fn expose() -> Self {
    Self::default()
  }

  /// The selected workspace as laid out, under a row of every workspace;
  /// a search dims the rest in place and lists the matches.
  #[must_use]
  pub fn activities() -> Self {
    Self {
      windows: OverviewWindows::Normal,
      margin: 48.0,
      search_style: OverviewExposeSearch::Dim,
      ..Self::default()
    }
  }

  /// Every workspace at the same size, top to bottom.
  #[must_use]
  pub fn stack() -> Self {
    Self {
      workspaces: OverviewWorkspaces::Vertical,
      windows: OverviewWindows::Normal,
      margin: 48.0,
      ..Self::default()
    }
  }

  /// The row of previews it shows, and the edge it sits along.
  #[must_use]
  pub fn row(&self) -> (OverviewWorkspaceRow, OverviewRowSide) {
    let row = match (self.workspaces, self.workspace_size) {
      (OverviewWorkspaces::Hidden, _) => OverviewWorkspaceRow::Hidden,
      (_, OverviewWorkspaceSize::Small) => OverviewWorkspaceRow::Compact,
      (_, OverviewWorkspaceSize::Large) => OverviewWorkspaceRow::Shown,
    };
    (row, self.workspaces.side())
  }

  /// How it opens and closes, given `animation.style`, and whether it
  /// cascades.
  #[must_use]
  pub fn zoom_style(
    &self,
    inherited: OverviewZoomStyle,
  ) -> (OverviewZoomStyle, bool) {
    match self.open_style {
      OverviewOpenStyle::Inherit => (inherited, false),
      OverviewOpenStyle::Zoom => (OverviewZoomStyle::Zoom, false),
      OverviewOpenStyle::Fade => (OverviewZoomStyle::Fade, false),
      OverviewOpenStyle::None => (OverviewZoomStyle::None, false),
      OverviewOpenStyle::Cascade => (OverviewZoomStyle::Zoom, true),
    }
  }

  /// `margin`, within 8 to 120 px.
  #[must_use]
  pub fn clamped_margin(&self) -> f32 {
    clamped(self.margin, (8.0, 120.0), Self::default().margin)
  }

  /// `zoom`, within what a list can lay out.
  #[must_use]
  pub fn clamped_zoom(&self) -> f32 {
    clamped(self.zoom, (0.2, 0.9), Self::default().zoom)
  }

  /// `workspace_gap`, within 0 to 200 px.
  #[must_use]
  pub fn clamped_workspace_gap(&self) -> f32 {
    clamped(
      self.workspace_gap,
      (0.0, 200.0),
      Self::default().workspace_gap,
    )
  }

  /// `unselected_opacity`, within 0.2 to 1.
  #[must_use]
  pub fn clamped_unselected_opacity(&self) -> f32 {
    clamped(self.unselected_opacity, (0.2, 1.0), 1.0)
  }

  /// `unselected_scale`, within 0.7 to 1.
  #[must_use]
  pub fn clamped_unselected_scale(&self) -> f32 {
    clamped(self.unselected_scale, (0.7, 1.0), 1.0)
  }

  /// `grid_columns`, at most 12; `None` to pick them by the room.
  #[must_use]
  pub fn clamped_grid_columns(&self) -> Option<usize> {
    usize::try_from(self.grid_columns.min(12))
      .ok()
      .filter(|columns| *columns > 0)
  }

  /// `max_size`, within 0.6 to 1.
  #[must_use]
  pub fn clamped_max_size(&self) -> f32 {
    clamped(self.max_size, (0.6, 1.0), Self::default().max_size)
  }

  /// `grow_small_windows`, within 0 to 0.6.
  #[must_use]
  pub fn clamped_grow_small_windows(&self) -> f32 {
    clamped(self.grow_small_windows, (0.0, 0.6), 0.0)
  }

  /// `rows_below`, within 0 to 0.7.
  #[must_use]
  pub fn clamped_rows_below(&self) -> f32 {
    clamped(self.rows_below, (0.0, 0.7), 0.0)
  }
}

impl Default for OverviewLayout {
  fn default() -> Self {
    Self {
      workspaces: OverviewWorkspaces::default(),
      windows: OverviewWindows::default(),
      margin: 32.0,
      open_style: OverviewOpenStyle::default(),
      workspace_size: OverviewWorkspaceSize::default(),
      scrolling_strip: OverviewStripView::default(),
      zoom: 0.5,
      workspace_gap: 28.0,
      workspace_names: OverviewStackNames::default(),
      unselected_opacity: 1.0,
      unselected_scale: 1.0,
      grid_columns: 0,
      arrange: OverviewExposeArrange::default(),
      window_gap: 24.0,
      max_size: 0.94,
      grow_small_windows: 0.0,
      rows_below: 0.0,
      window_titles: OverviewExposeTitles::default(),
      app_icons: false,
      minimized_windows: OverviewExposeMinimized::default(),
      search_style: OverviewExposeSearch::default(),
      search_scope: OverviewExposeSearchScope::default(),
      letter_hints: OverviewExposeHints::default(),
      enlarge_key: OverviewPeekKey::default(),
      pick_on_release: false,
    }
  }
}

/// A layout and the name the config gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewNamedLayout {
  pub name: String,
  pub layout: OverviewLayout,
}

impl OverviewNamedLayout {
  /// The layouts without any in the config: the exposé alone.
  #[must_use]
  pub fn defaults() -> Vec<Self> {
    vec![Self::new("expose", OverviewLayout::expose())]
  }

  /// The activities, the stack and the exposé, in that order: every
  /// preset, for tests that go through layouts.
  #[cfg(test)]
  pub(crate) fn presets() -> Vec<Self> {
    vec![
      Self::new("activities", OverviewLayout::activities()),
      Self::new("stack", OverviewLayout::stack()),
      Self::new("expose", OverviewLayout::expose()),
    ]
  }

  fn new(name: &str, layout: OverviewLayout) -> Self {
    Self {
      name: name.to_string(),
      layout,
    }
  }
}

/// `value` within `range`, or `default` if it isn't a number.
fn clamped(value: f32, range: (f32, f32), default: f32) -> f32 {
  if value.is_finite() {
    value.clamp(range.0, range.1)
  } else {
    default
  }
}

/// What the overview shows behind its cards.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWallpaperStyle {
  /// The wallpaper kept sharp on a rounded panel where the shown
  /// workspace sits, over a plain color: the desktop shrunk as a whole.
  #[default]
  Framed,

  /// The wallpaper over the whole screen, blurred and tinted.
  Blurred,
}

/// The wallpaper behind the overview's cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewWallpaper {
  pub style: OverviewWallpaperStyle,

  /// Around the framed panel.
  pub color: Color,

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

impl OverviewWallpaper {
  /// Itself when framed, `None` when blurred.
  #[must_use]
  pub fn framed(&self) -> Option<Self> {
    (self.style == OverviewWallpaperStyle::Framed).then_some(*self)
  }
}

/// How the overview opens and closes.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewZoomStyle {
  /// Everything zooms out of the workspace on screen as one, and back
  /// into the one picked, as hyprexpo and niri do.
  #[default]
  Zoom,

  /// It fades in over the desktop settling from a little larger, and
  /// fades back out growing.
  Fade,

  /// At once.
  None,
}

/// How the activities change the workspace they show large.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewSwitchStyle {
  /// The new one slides in from the side its miniature is on, as a
  /// workspace switch does, and the last one out the other way.
  #[default]
  Slide,

  /// One fades into the other in place.
  Fade,

  /// The new one's windows fly out of its miniature, and the last one's
  /// back into theirs.
  Miniature,
}

/// An easing curve sampled at even steps from progress 0 to 1, so the
/// overview's thread needn't know how the config describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewCurve {
  samples: Vec<f32>,
  is_spring: bool,
}

impl OverviewCurve {
  /// The curve through `samples`, taken at even steps from 0 to 1; a
  /// straight line for fewer than two.
  #[must_use]
  pub fn new(samples: Vec<f32>) -> Self {
    Self {
      samples,
      is_spring: false,
    }
  }

  /// A spring's curve, sampled until it settles: a zoom on it may end
  /// once what moves is close enough (see `Zoom::trimmed`).
  #[must_use]
  pub fn spring(samples: Vec<f32>) -> Self {
    Self {
      samples,
      is_spring: true,
    }
  }

  #[must_use]
  pub fn is_spring(&self) -> bool {
    self.is_spring
  }

  /// Progress from which it stays within `epsilon` of 1 for good.
  #[must_use]
  #[allow(clippy::cast_precision_loss)]
  pub fn settled_from(&self, epsilon: f32) -> f32 {
    let steps = self.samples.len().saturating_sub(1);
    let is_off = |sample: f32| (1.0 - sample).abs() >= epsilon;
    let Some(last_off) = self.samples.iter().rposition(|&s| is_off(s))
    else {
      return 0.0;
    };
    if last_off >= steps {
      return 1.0;
    }

    // Where the line to the next sample crosses into the band.
    let (from, to) = (self.samples[last_off], self.samples[last_off + 1]);
    let edge = if from < 1.0 {
      1.0 - epsilon
    } else {
      1.0 + epsilon
    };
    let part = if (to - from).abs() > f32::EPSILON {
      ((edge - from) / (to - from)).clamp(0.0, 1.0)
    } else {
      0.0
    };
    (last_off as f32 + part) / steps as f32
  }

  /// Its value at `progress`, between the samples either side of it.
  #[must_use]
  #[allow(clippy::cast_precision_loss)]
  pub fn at(&self, progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    let steps = self.samples.len().saturating_sub(1);
    if steps == 0 {
      return progress;
    }

    let position = progress * steps as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = (position.floor() as usize).min(steps - 1);
    let (from, to) = (self.samples[index], self.samples[index + 1]);
    from + (to - from) * (position - index as f32)
  }
}

impl Default for OverviewCurve {
  /// Fast at first, gently settling: a quartic ease-out.
  fn default() -> Self {
    Self::new(
      (0..=32_u8)
        .map(|step| 1.0 - (1.0 - f32::from(step) / 32.0).powi(4))
        .collect(),
    )
  }
}

/// How cards and windows head where they go next.
#[derive(Clone, Debug, PartialEq)]
pub enum OverviewPace {
  /// On a spring; sent elsewhere mid-way, it keeps its speed.
  Spring(OverviewSpringPace),

  /// Along `curve` over `duration_ms` (at once for 0); sent elsewhere
  /// mid-way, it starts the curve over from where it is.
  Curve {
    duration_ms: f32,
    curve: Arc<OverviewCurve>,
  },
}

/// A spring settling within about `settle_ms` (at once for 0),
/// overshooting by `bounce`, from 0 to 0.8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewSpringPace {
  pub settle_ms: f32,
  pub bounce: f32,
}

impl OverviewSpringPace {
  /// There on the next frame.
  pub const INSTANT: Self = Self {
    settle_ms: 0.0,
    bounce: 0.0,
  };

  /// The pace of a spring of unit mass with `damping_ratio` and
  /// `stiffness`, as near as the overview's springs come: dying away as
  /// fast, and overshooting as far, up to their most bounce.
  #[must_use]
  pub fn of_spring(damping_ratio: f32, stiffness: f32) -> Self {
    let omega = stiffness.max(0.0).sqrt();
    let damping = damping_ratio.max(1.0 - MAX_BOUNCE);
    // Overdamped, it creeps in at the slower of its two rates.
    let decay = if damping > 1.0 {
      omega * (damping - (damping * damping - 1.0).sqrt())
    } else {
      omega * damping
    };

    Self {
      settle_ms: if decay > 0.0 {
        SETTLED_DECAY * 1000.0 / decay
      } else {
        0.0
      },
      bounce: 1.0 - damping.min(1.0),
    }
  }
}

impl From<OverviewSpringPace> for OverviewPace {
  fn from(spring: OverviewSpringPace) -> Self {
    Self::Spring(spring)
  }
}

/// How the overview marks the selected or hovered window.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewWindowHighlight {
  pub style: OverviewWindowHighlightStyle,

  /// The ring's thickness, or how far the glow reaches, in logical
  /// pixels.
  pub width: f32,

  /// Space between the window and its ring or glow, in logical pixels.
  pub gap: f32,
}

impl Default for OverviewWindowHighlight {
  fn default() -> Self {
    Self {
      style: OverviewWindowHighlightStyle::default(),
      width: 2.0,
      gap: 0.0,
    }
  }
}

/// What marks the selected or hovered window in the overview.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewWindowHighlightStyle {
  /// A ring in the accent color.
  #[default]
  Ring,

  /// A soft glow in the accent color, fading out from the window's edge.
  Glow,

  /// Nothing; the title tag under it still shows which it is.
  None,
}

/// Extra flourishes of the overview, each of which can be turned off.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewEffects {
  /// Soft glow of the accent color around the selected workspace.
  pub glow: bool,

  /// Whether the glow slowly breathes. Keeps the overview animating on
  /// every frame while it is open.
  pub pulse: bool,

  /// A ring spreading out of a card as it is clicked, or as a window
  /// lands on it, and drawing in on a window closed from the overview.
  pub ripples: bool,

  /// Particles bursting out of where a dropped window lands, over the
  /// overview.
  pub drop_particles: ParticleEffects,

  /// Particles thrown off the edges of a window closed from the
  /// overview, once it is gone.
  pub close_particles: ParticleEffects,

  /// Particles thrown off the shown workspace as the overview settles
  /// open.
  pub open_particles: ParticleEffects,

  /// Particles thrown off the windows of each workspace the overview
  /// zooms into as it closes, as the zoom lands.
  pub exit_particles: ParticleEffects,

  /// Whether a card wobbles as a window lands on it.
  pub jelly: bool,

  /// Delay between one card and the next as they pop in on open, in
  /// milliseconds; `0` brings them in together.
  pub stagger_ms: u32,

  /// How far a hovered card leans toward the cursor, in logical pixels;
  /// `0` keeps it still.
  pub lean: f32,

  /// How much the cards dim while another is hovered, from `0` (not at
  /// all) to `1`.
  pub dim: f32,

  /// How much a dragged window stretches with its speed, and squashes as
  /// it stops, from `0` (not at all) to `1`.
  pub squash: f32,

  /// Fading copies of a dragged window's outline trailing it; `0` for
  /// none, at most `MAX_TRAIL`.
  pub trail: u32,

  /// How much the picked window grows in the large view of the
  /// activities and the exposé, as a fraction of its size.
  pub window_lift: f32,
}

impl OverviewEffects {
  /// Most copies trailing a dragged window.
  pub const MAX_TRAIL: u32 = 8;

  /// Every effect off.
  pub const NONE: Self = Self {
    glow: false,
    pulse: false,
    ripples: false,
    drop_particles: ParticleEffects::NONE,
    close_particles: ParticleEffects::NONE,
    open_particles: ParticleEffects::NONE,
    exit_particles: ParticleEffects::NONE,
    jelly: false,
    stagger_ms: 0,
    lean: 0.0,
    dim: 0.0,
    squash: 0.0,
    trail: 0,
    window_lift: 0.0,
  };
}

impl Default for OverviewEffects {
  fn default() -> Self {
    // Calm, as an OS's own overview: the picked window growing a
    // little and the other cards dimming a little under the cursor, the
    // windows flying out as one. The rest is there to turn on.
    Self {
      window_lift: 0.04,
      dim: 0.12,
      ..Self::NONE
    }
  }
}

/// The layout the overview shows: one of `OverviewStyle::layouts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OverviewLayoutMode {
  /// Its place among the style's layouts, which `Tab` goes through.
  pub index: usize,

  pub layout: OverviewLayout,
}

impl OverviewLayoutMode {
  #[must_use]
  pub fn new(index: usize, layout: OverviewLayout) -> Self {
    Self { index, layout }
  }

  /// The layout `Tab` goes on to among `layouts`, or `Shift` + `Tab`
  /// back to for `is_back`.
  #[must_use]
  pub fn step(
    self,
    layouts: &[OverviewNamedLayout],
    is_back: bool,
  ) -> Self {
    let count = layouts.len();
    if count == 0 {
      return self;
    }
    let index = if is_back {
      (self.index + count - 1) % count
    } else {
      (self.index + 1) % count
    };
    Self::new(index, layouts[index].layout)
  }

  /// This layout as `layouts` have it now, e.g. after a config reload;
  /// the first one if it is gone.
  #[must_use]
  pub fn refreshed(self, layouts: &[OverviewNamedLayout]) -> Self {
    layouts.get(self.index).map_or_else(
      || {
        layouts
          .first()
          .map_or(self, |first| Self::new(0, first.layout))
      },
      |named| Self::new(self.index, named.layout),
    )
  }

  /// The activities, as `OverviewNamedLayout::presets` has it.
  #[cfg(test)]
  pub(crate) fn activities() -> Self {
    Self::new(0, OverviewLayout::activities())
  }

  /// The preset stack.
  #[cfg(test)]
  pub(crate) fn stack() -> Self {
    Self::new(1, OverviewLayout::stack())
  }

  /// The preset exposé.
  #[cfg(test)]
  pub(crate) fn expose() -> Self {
    Self::new(2, OverviewLayout::expose())
  }

  /// Every preset, in the order `Tab` goes through them.
  #[cfg(test)]
  pub(crate) fn all() -> [Self; 3] {
    [Self::activities(), Self::stack(), Self::expose()]
  }

  /// Whether the selected workspace's windows show on their own rather
  /// than on its card: always beside a row of previews or with it
  /// hidden; in a list, lifted off its card while they spread.
  #[must_use]
  pub fn has_scene(self) -> bool {
    !self.is_list() || self.layout.windows == OverviewWindows::Spread
  }

  /// Whether the workspaces scroll past as a list.
  #[must_use]
  pub fn is_list(self) -> bool {
    self.layout.workspaces.is_list()
  }

  /// Whether the workspaces wait in a grid.
  #[must_use]
  pub fn is_grid(self) -> bool {
    self.layout.workspaces == OverviewWorkspaces::Grid
  }

  /// This layout as it shows while `is_searching`: a grid's laid-out
  /// windows lift off the selected card as spread ones do, so the search
  /// shows its matches in a scene, as its `search_style` has it.
  #[must_use]
  pub fn shown(self, is_searching: bool) -> Self {
    if is_searching && self.is_grid() {
      let mut shown = self;
      shown.layout.windows = OverviewWindows::Spread;
      shown
    } else {
      self
    }
  }

  /// Whether its scene spreads the windows out rather than showing them
  /// as laid out.
  #[must_use]
  pub fn spreads_windows(self) -> bool {
    self.layout.windows == OverviewWindows::Spread
  }

  /// Whether a search's matches show in its scene as the results, so the
  /// search box lists none: among spread windows, spread or gathered
  /// there, or alone above the shelf. Only laid-out windows with the rest
  /// dimmed, or cards, leave the matches to a list.
  #[must_use]
  pub fn shows_matches_in_scene(self) -> bool {
    self.has_scene()
      && (self.layout.windows == OverviewWindows::Spread
        || self.layout.search_style != OverviewExposeSearch::Dim
        || self.layout.search_scope == OverviewExposeSearchScope::All)
  }
}

/// What one of the WM's keybindings does in the open overview, which has
/// the keyboard: what its command would do on the desktop, done to the
/// overview's selection instead.
#[derive(Clone, Debug, PartialEq)]
pub enum OverviewInput {
  /// Put the selection on the WM's focus as the latest frame has it,
  /// after a keybinding of the WM's ran on what is picked.
  FollowFocus,

  /// Switch to the named workspace and close, or drop the carried window
  /// there.
  FocusWorkspace(String),

  /// Send the picked or carried window to the named workspace.
  MoveToWorkspace(String),

  /// The same for the special workspace.
  FocusSpecialWorkspace,
  MoveToSpecialWorkspace,

  /// Select the next or previous workspace, as the wheel does.
  NextWorkspace,
  PreviousWorkspace,

  /// Close the picked window.
  CloseWindow,
}

/// A new overview session, unique across the process, so actions of one
/// overview can't be taken for those of another after the WM swaps them.
pub(crate) fn next_session() -> u64 {
  static LAST: AtomicU64 = AtomicU64::new(0);
  LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// What the user did in the overview.
///
/// `monitor` is the ID of the screen it was picked on, which an inactive
/// workspace is activated on and the special workspace summoned to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverviewAction {
  /// Focus the window with this handle, switching to its workspace.
  FocusWindow { hwnd: isize, monitor: u128 },

  /// Switch to the named workspace.
  FocusWorkspace { name: String, monitor: u128 },

  /// Move the window with this handle to the named workspace. The
  /// overview stays open.
  MoveWindow {
    hwnd: isize,
    workspace: String,
    monitor: u128,
  },

  /// Move the window with this handle to where dragging it to `point` on
  /// the named workspace and letting go would put it, in the screen
  /// coordinates its windows sit at, displayed or not: e.g. beside the
  /// window there. A window that isn't tiling only moves there. The
  /// overview stays open.
  PlaceWindow {
    hwnd: isize,
    workspace: String,
    monitor: u128,
    point: Point,
  },

  /// Close the window with this handle. The overview stays open.
  CloseWindow(isize),

  /// What is picked changed: what the WM's own keybindings act on while
  /// the overview is open. `None` leaves them on the WM's focus. The
  /// overview stays open.
  Pick(Option<OverviewPick>),

  /// Close the overview, giving focus back to the window that had it.
  Cancel,

  /// Another window took focus, which closed the overview.
  Deactivated,

  /// The overview's windows hid, once it closed (after its zoom into the
  /// pick), so what the WM held off while it was on screen resumes.
  Hidden,

  /// Something done in the settings panel. The overview stays open.
  Settings(OverviewSettingsAction),
}

/// What is picked in the overview, which the WM focuses before running a
/// keybinding of its own: `monitor` is the ID of the screen it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverviewPick {
  /// The window with this handle.
  Window { hwnd: isize, monitor: u128 },

  /// The named workspace, browsed: its focused window.
  Workspace { name: String, monitor: u128 },
}
