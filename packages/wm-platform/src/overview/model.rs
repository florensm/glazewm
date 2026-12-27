//! What the WM and the overview tell each other: what it shows, sent by
//! the WM as a whole, and what is done in it.

use std::sync::{
  atomic::{AtomicU64, Ordering},
  Arc,
};

use crate::{
  overview::{
    look::{
      OverviewBackdrop, OverviewOutline, OverviewPanel, OverviewShadow,
    },
    settings::{OverviewSettings, OverviewSettingsAction},
    style::{OverviewCards, OverviewSearch},
  },
  Color, Point, Rect,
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

  pub style: OverviewStyle,

  /// The settings panel's contents, while it is open.
  pub settings: Option<Arc<OverviewSettings>>,

  /// Docked beside the windows: it never takes the keyboard, and stays
  /// open when something in it is picked or focus moves elsewhere.
  pub is_dock: bool,
}

/// The overview of one monitor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverviewScreen {
  /// The WM's ID of the monitor, which actions picked on it carry.
  pub id: u128,

  /// Working area of the monitor: where its workspaces lay out their
  /// windows, which the workspaces' cards show.
  pub rect: Rect,

  /// What the overview covers on the monitor: its bounds, the space
  /// reserved by app bars or the taskbar included, its working area, or
  /// a dock's strip.
  pub bounds: Rect,

  pub scale_factor: f32,

  /// The monitor's number, from 0 left to right, and its device's names,
  /// for a `MonitorSelector` to match.
  pub number: usize,
  pub names: Vec<String>,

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
}

impl OverviewWorkspace {
  /// Its window `hwnd`, if it has it.
  #[must_use]
  pub fn window(&self, hwnd: isize) -> Option<&OverviewWindow> {
    self.windows.iter().find(|window| window.hwnd == hwnd)
  }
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

  pub is_minimized: bool,

  /// A tab of a stack other than its shown one: it has no preview of its
  /// own, and shows as a tab in its stack's tab bar.
  pub is_hidden_tab: bool,

  /// Opacity its `transparency` effect gives it, from 0 to 255; DWM's
  /// thumbnails of it don't carry it.
  pub opacity: u8,

  /// Its border as the WM draws it while it isn't focused, if it has one.
  pub border: Option<OverviewBorder>,

  /// Its border as the WM draws it while focused, which it takes while
  /// selected.
  pub selected_border: Option<OverviewBorder>,

  /// Radius of its corners as Windows rounds them on the desktop, in
  /// physical pixels; 0 for square ones.
  pub corner_radius: f32,
}

/// A window's border, as the WM's border overlay draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewBorder {
  /// Its color, the overlay's opacity taken in.
  pub color: Color,

  /// How far it reaches past the window's edge, in physical pixels.
  pub width: f32,

  /// How far it also reaches in under the window's edge, in physical
  /// pixels.
  pub overlap: f32,

  /// Corner radius of its outer edge, in physical pixels.
  pub corner_radius: f32,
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

/// Look of the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewStyle {
  /// Highlights of the settings panel and search.
  pub accent: Color,

  /// Background of the settings panel.
  pub card: Color,

  /// Behind a window with no picture yet, and the search box.
  pub surface: Color,

  pub text: Color,
  pub subtext: Color,

  /// Corner radius of a card, in logical pixels.
  pub corner_radius: f32,

  pub font_family: String,

  /// How the cards are laid out, sized and moved.
  pub cards: OverviewCards,

  /// How the search looks and matches.
  pub search: OverviewSearch,

  /// Color of the cards' names.
  pub label: Color,

  /// The line round the selected card.
  pub outline: OverviewOutline,

  /// The shadow under each card.
  pub shadow: OverviewShadow,

  /// What shows behind the cards.
  pub backdrop: OverviewBackdrop,

  /// The panel under the cards.
  pub panel: OverviewPanel,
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
