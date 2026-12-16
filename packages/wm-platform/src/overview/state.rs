//! What the overview is doing, and how keys and the mouse change it, kept
//! free of drawing so it can be tested.
//!
//! The keyboard moves through three steps, one space bar at a time:
//! browsing workspaces, picking a window inside one, and carrying a window
//! to another workspace. The mouse does the same directly: click to go,
//! drag to move.
//!
//! Every typed character goes to the search, so no command is on a
//! letter, digit or symbol: commands are on the keys that type nothing
//! (arrows, `Tab`, `Delete`, ...) and on `Alt` chords, which mirror the
//! sample config's workspace keybindings. Keybindings the WM takes before
//! they get here act on what is picked: the WM focuses it and runs them
//! itself, or, for those on workspaces, hands them over as an
//! [`OverviewInput`].
//!
//! Each monitor has a screen of its own, and the keyboard is on one of
//! them at a time. Workspaces are indexed across every screen, screen
//! after screen, so a window can be carried, dragged or searched for
//! anywhere.

use std::{borrow::Cow, ops::Range, sync::Arc};

use crate::{
  overview::{
    layout::RectF,
    settings::{
      OverviewSettingId, OverviewSettings, OverviewSettingsAction,
      SettingsFocus, SettingsPart,
    },
  },
  OverviewAction, OverviewExposeHints, OverviewFrame, OverviewInput,
  OverviewLayoutMode, OverviewNamedLayout, OverviewOnScreen,
  OverviewPeekKey, OverviewPick, OverviewRowSide, OverviewScreen,
  OverviewStackDirection, OverviewWindow, OverviewWorkspace, Point, Rect,
};

/// Where the keyboard is in the overview's flow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
  /// Browsing workspaces.
  #[default]
  Spaces,

  /// Inside the selected workspace, picking a window.
  Windows,

  /// Holding a window, picking a workspace to put it on.
  Carrying,
}

/// A key press the overview acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
  Left,
  Right,
  Up,
  Down,
  Home,
  End,
  Enter,
  Space,
  Backspace,

  /// `Backspace` with `Ctrl` held.
  CtrlBackspace,
  Delete,
  Tab,

  /// `Tab` with `Shift` held.
  BackTab,

  /// `←` and `→` with `Shift` held.
  ShiftLeft,
  ShiftRight,
  Escape,
  F1,
  F2,

  /// A typed character other than whitespace.
  Text(char),

  /// A letter, digit or `-` pressed with `Alt` held, in lower case.
  Alt(char),

  /// The same with `Shift` held too.
  AltShift(char),
}

impl Key {
  /// How the shortcut sheet shows it.
  fn label(self) -> String {
    match self {
      Self::Left => "\u{2190}".into(),
      Self::Up => "\u{2191}".into(),
      Self::Down => "\u{2193}".into(),
      Self::Right => "\u{2192}".into(),
      Self::Home => "Home".into(),
      Self::End => "End".into(),
      Self::Enter => "\u{23ce}".into(),
      Self::Space => "Space".into(),
      Self::Backspace => "\u{232b}".into(),
      Self::CtrlBackspace => "Ctrl+\u{232b}".into(),
      Self::Delete => "Del".into(),
      Self::Tab => "Tab".into(),
      Self::BackTab => "\u{21e7}Tab".into(),
      Self::ShiftLeft => "\u{21e7}\u{2190}".into(),
      Self::ShiftRight => "\u{21e7}\u{2192}".into(),
      Self::Escape => "Esc".into(),
      Self::F1 => "F1".into(),
      Self::F2 => "F2".into(),
      Self::Text(text) => text.to_string(),
      Self::Alt(key) => format!("Alt+{}", key.to_ascii_uppercase()),
      Self::AltShift(key) => {
        format!("Alt+\u{21e7}{}", key.to_ascii_uppercase())
      }
    }
  }
}

/// What a key does. None is on a key that types a character, which all
/// go to the search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
  Cancel,
  ShowShortcuts,

  /// Open the settings panel.
  ShowSettings,
  CloseWindow,

  /// The next match of a search, or else the next layout.
  Next,

  /// The previous match of a search, or else the previous layout.
  Previous,
  Space,
  Back,

  /// Clear a search's whole query; nothing without one.
  ClearSearch,
  Move(Toward),
  First,
  Last,
  Enter,

  /// Go to the special workspace.
  Special,

  /// Send the picked or carried window to the special workspace.
  SendToSpecial,

  /// Go to the workspace of a digit.
  Workspace(u8),

  /// Send the picked or carried window to the workspace of a digit.
  SendToWorkspace(u8),

  /// Send the picked or carried window to the next workspace on its
  /// screen (or the previous one, `false`), following it there.
  SendAlong(bool),
}

/// The keys of every command but those of a digit, which `Alt` and
/// `Alt` + `Shift` with it give. The shortcut sheet shows the first key
/// of each.
const BINDINGS: &[(Command, &[Key])] = &[
  (Command::Cancel, &[Key::Escape]),
  (Command::ShowShortcuts, &[Key::F1]),
  (Command::ShowSettings, &[Key::F2]),
  (Command::CloseWindow, &[Key::Delete]),
  (Command::Next, &[Key::Tab]),
  (Command::Previous, &[Key::BackTab]),
  (Command::Space, &[Key::Space]),
  (Command::Back, &[Key::Backspace]),
  (Command::ClearSearch, &[Key::CtrlBackspace]),
  (Command::Move(Toward::Left), &[Key::Left]),
  (Command::Move(Toward::Right), &[Key::Right]),
  (Command::Move(Toward::Up), &[Key::Up]),
  (Command::Move(Toward::Down), &[Key::Down]),
  (Command::First, &[Key::Home]),
  (Command::Last, &[Key::End]),
  (Command::Enter, &[Key::Enter]),
  (Command::Special, &[Key::Alt('-')]),
  (Command::SendToSpecial, &[Key::AltShift('-')]),
  (Command::SendAlong(false), &[Key::ShiftLeft]),
  (Command::SendAlong(true), &[Key::ShiftRight]),
];

impl Command {
  fn of(key: Key) -> Option<Self> {
    let digit =
      |key: char| key.to_digit(10).and_then(|d| u8::try_from(d).ok());

    match key {
      Key::Alt(key) if key.is_ascii_digit() => {
        return digit(key).map(Self::Workspace);
      }
      Key::AltShift(key) if key.is_ascii_digit() => {
        return digit(key).map(Self::SendToWorkspace);
      }
      _ => {}
    }

    BINDINGS
      .iter()
      .find(|(_, keys)| keys.contains(&key))
      .map(|(command, _)| *command)
  }

  /// The key the shortcut sheet shows for it.
  fn label(self) -> String {
    match self {
      Self::Workspace(_) => "Alt+1\u{2013}9".into(),
      Self::SendToWorkspace(_) => "Alt+\u{21e7}1\u{2013}9".into(),
      _ => BINDINGS
        .iter()
        .find(|(command, _)| *command == self)
        .and_then(|(_, keys)| keys.first())
        .map_or_else(String::new, |key| key.label()),
    }
  }
}

/// How the shortcut sheet shows the WM's own keybindings, which act on
/// what is picked.
const WM_KEYBINDINGS: &str = "Keybindings";

/// The labels of `commands`, one after another.
fn joined_labels(commands: impl IntoIterator<Item = Command>) -> String {
  commands.into_iter().map(Command::label).collect()
}

/// A way to move the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
  Left,
  Right,
  Up,
  Down,
}

impl Toward {
  /// Every way, in the order the shortcut sheet shows their arrows.
  const ALL: [Self; 4] = [Self::Left, Self::Up, Self::Down, Self::Right];

  fn opposite(self) -> Self {
    match self {
      Self::Left => Self::Right,
      Self::Right => Self::Left,
      Self::Up => Self::Down,
      Self::Down => Self::Up,
    }
  }
}

/// What is under the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hit {
  pub workspace: Option<usize>,
  pub window: Option<isize>,
  pub control: Option<Control>,

  /// Where in `workspace` it is, in the screen coordinates its windows
  /// sit at, displayed or not.
  pub point: Option<(i32, i32)>,
}

/// A control of the search line or the search box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
  /// The search field, which typing goes to wherever the cursor is.
  Search,

  /// The chip beside it, which shows the keyboard shortcuts.
  Shortcuts,

  /// A row of the search box's list: the match of this window.
  Result(isize),

  /// The button closing this window.
  Close(isize),

  /// A part of the settings panel.
  Setting(SettingsPart),
}

/// Keyboard shortcuts of one step, as the shortcut sheet lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShortcutGroup {
  pub title: &'static str,
  pub shortcuts: Vec<Shortcut>,
}

/// A key and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shortcut {
  pub key: String,
  pub action: String,
}

impl Shortcut {
  fn new(key: &str, action: &str) -> Self {
    Self {
      key: key.to_string(),
      action: action.to_string(),
    }
  }
}

/// Most matches the search box lists at once; it scrolls to keep the
/// one it is on in view.
pub(crate) const MAX_RESULTS: usize = 6;

/// The search, as every screen shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchField {
  pub query: String,

  pub hits: usize,

  /// Which of its matches the list is on, from 0, if any.
  pub current: Option<usize>,

  /// The matches the list shows, from match `first` on.
  pub results: Vec<SearchResult>,
  pub first: usize,

  /// Whether it lists its matches: not where the scene shows them as the
  /// results themselves (see
  /// `OverviewLayoutMode::shows_matches_in_scene`), so the list would
  /// only cover them.
  pub lists: bool,
}

/// A match as the search box lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchResult {
  pub hwnd: isize,
  pub title: String,
  pub process_name: String,

  /// Name its workspace's card shows.
  pub workspace: String,
}

/// A window being dragged with the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Drag {
  pub hwnd: isize,

  /// Where the cursor is, in physical screen coordinates.
  pub position: (f32, f32),

  /// Workspace it would be dropped on.
  pub target: Option<usize>,

  /// Where in `target`, as `Hit::point` has it.
  pub point: Option<(i32, i32)>,
}

/// A window matching the search, and the workspace it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Match {
  workspace: usize,
  hwnd: isize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
  position: (f32, f32),
  hit: Hit,
}

/// One screen's place in the interaction.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScreenCursor {
  /// Its monitor's ID, which actions picked on it carry.
  pub monitor: u128,

  /// Working area of its monitor, which the arrows go between screens
  /// by.
  pub rect: Rect,

  /// Its workspaces among every screen's.
  pub cards: Range<usize>,

  /// Workspace it shows: the selected one while it has the keyboard.
  pub shown: usize,
}

/// How the picked window was picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickedBy {
  /// Pointed at with the mouse, or the strip panned under it: the stack
  /// leaves its strip where it is rather than panning the pick into view
  /// under the cursor.
  Mouse,

  /// Any other way, e.g. with the arrows or a search.
  Other,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Interaction {
  /// A cursor per screen, in the order the arrows go through them.
  pub screens: Vec<ScreenCursor>,

  /// Screen the keyboard is on.
  pub active: usize,

  pub mode: Mode,
  pub layout: OverviewLayoutMode,

  /// Window picked inside the selected workspace.
  pub selected_window: Option<isize>,

  /// How the picked window was picked.
  picked_by: PickedBy,

  /// Window held while picking a workspace for it.
  pub carried: Option<isize>,

  /// Search query, over every screen's windows: a search is on while
  /// there is one.
  pub query: String,

  /// Windows matching `query`, best first. Found as the query or the
  /// workspaces change, rather than for each key and screen that asks.
  matches: Vec<Match>,

  /// Match the search's list is on: the first as the query changes, then
  /// whichever was stepped to. Typing never moves the view; stepping
  /// does.
  match_index: Option<usize>,

  /// Whether the sheet of keyboard shortcuts is open.
  pub shows_shortcuts: bool,

  /// The settings panel's selection, while it is open.
  settings_cursor: Option<SettingsCursor>,

  /// The settings panel's contents, as of the latest frame.
  pub settings: Option<Arc<OverviewSettings>>,

  /// Workspace under the cursor.
  pub hover: Option<usize>,

  /// Control under the cursor.
  pub hover_control: Option<Control>,

  press: Option<Press>,
  pub drag: Option<Drag>,

  /// Way the last arrow or wheel step found nowhere to go, until the
  /// screen with the keyboard takes it to bump that way.
  nudge: Option<Toward>,

  /// Cursor travel before a press becomes a drag.
  drag_threshold: f32,

  /// Numbered workspaces without a card that digit keys still reach.
  pub digit_workspaces: Vec<String>,

  /// Where the selected workspace's windows show, first to last, for the
  /// arrows to move between them. Empty until laid out, which leaves
  /// them where they are on screen.
  pub nav: Vec<(isize, RectF)>,

  /// Columns of the grid of workspaces the screen with the keyboard laid
  /// out, for the arrows to go up and down it; `None` until laid out, or
  /// outside a grid.
  pub grid_columns: Option<usize>,

  /// Every layout, which `Tab` goes through.
  pub layouts: Vec<OverviewNamedLayout>,

  /// The modifier of the keybinding that opened it, while still held,
  /// and the selection then: letting go of it picks once that moved.
  opener: Option<(Modifier, Selection)>,

  /// Whether `Alt` is held for the exposé's hints.
  shows_hints: bool,

  /// Whether `Ctrl` is held to peek at the picked window.
  is_peeking: bool,

  /// Where the WM's focus was as it opened, which closing without a pick
  /// goes back to.
  start_focus: WmFocus,

  /// Where the WM's focus is, as of the latest frame.
  pub wm_focus: WmFocus,
}

/// Where the WM's focus is, as a frame has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct WmFocus {
  pub window: Option<isize>,
  pub workspace: Option<String>,

  /// Monitor of the focused workspace.
  pub monitor: Option<u128>,
}

impl WmFocus {
  pub fn of(frame: &OverviewFrame) -> Self {
    Self {
      window: frame.focused_window,
      workspace: frame.focused_workspace.clone(),
      monitor: frame
        .screens
        .iter()
        .find(|screen| screen.is_focused)
        .map(|screen| screen.id),
    }
  }
}

/// Where the settings panel's selection is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SettingsCursor {
  /// Row selected, counting group after group.
  index: usize,

  /// Setting of that row, which the selection stays on as rows come and
  /// go, e.g. those only some layouts have.
  id: Option<OverviewSettingId>,
}

/// Steps `Shift` with `←` or `→` changes a setting by in the settings
/// panel.
const COARSE_STEPS: i32 = 5;

/// A modifier key, which the overview follows on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Modifier {
  Alt,
  Ctrl,
  Shift,
  Win,
}

/// Workspace, step and window the keyboard is on.
type Selection = (usize, Mode, Option<isize>);

/// What a layout's own modifier keys do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExposeKeys {
  /// Holding `Alt` shows a letter on each window to pick it by.
  pub hints: bool,
  /// Holding `Ctrl` enlarges the picked window.
  pub peek: bool,
  /// Letting go of the opening keybinding's modifier picks.
  pub release_picks: bool,
}

impl ExposeKeys {
  /// Those of `layout`: hints and peeks only on the windows of a scene.
  pub fn of(layout: OverviewLayoutMode) -> Self {
    let has_scene = layout.has_scene();
    let layout = layout.layout;
    Self {
      hints: has_scene && layout.letter_hints == OverviewExposeHints::Alt,
      peek: has_scene && layout.enlarge_key == OverviewPeekKey::Ctrl,
      release_picks: layout.pick_on_release,
    }
  }
}

/// Letters the exposé's hints take, in order: no `h` `j` `k` `l`, which
/// the sample config's `Alt` keybindings take.
const HINT_LETTERS: &str = "asdfgqwertyuiopzxcvbnm";

impl Interaction {
  /// Starts out on the focused screen, and each screen on its displayed
  /// workspace.
  pub fn new(
    screens: &[OverviewScreen],
    layout: OverviewLayoutMode,
    drag_threshold: f32,
  ) -> Self {
    Self {
      screens: cursors(screens),
      active: screens
        .iter()
        .position(|screen| screen.is_focused)
        .unwrap_or(0),
      mode: Mode::Spaces,
      layout,
      selected_window: None,
      picked_by: PickedBy::Other,
      carried: None,
      query: String::new(),
      matches: Vec::new(),
      match_index: None,
      shows_shortcuts: false,
      settings_cursor: None,
      settings: None,
      hover: None,
      hover_control: None,
      press: None,
      drag: None,
      nudge: None,
      drag_threshold,
      digit_workspaces: Vec::new(),
      nav: Vec::new(),
      grid_columns: None,
      layouts: Vec::new(),
      opener: None,
      shows_hints: false,
      is_peeking: false,
      start_focus: WmFocus::default(),
      wm_focus: WmFocus::default(),
    }
  }

  /// Notes where the WM's focus is as it opens.
  pub fn opened_on(&mut self, focus: WmFocus) {
    self.start_focus = focus.clone();
    self.wm_focus = focus;
  }

  /// Index of the selected workspace: the one shown on the screen with the
  /// keyboard.
  pub fn selected(&self) -> usize {
    self
      .screens
      .get(self.active)
      .map_or(0, |screen| screen.shown)
  }

  /// Keeps the selection on the same workspaces and windows when what is
  /// shown changes from `old` to `screens`.
  pub fn sync(
    &mut self,
    old: &[OverviewWorkspace],
    screens: &[OverviewScreen],
  ) {
    let new = all_workspaces(screens);
    let mut cursors = cursors(screens);

    // The same workspace on the same monitor: the special workspace's
    // card is on every screen.
    let remap = |index: usize| {
      let monitor = self
        .screens
        .iter()
        .find(|screen| screen.cards.contains(&index))?
        .monitor;
      let name = &old.get(index)?.name;

      cursors
        .iter()
        .find(|screen| screen.monitor == monitor)?
        .cards
        .clone()
        .find(|index| new.get(*index).is_some_and(|w| w.name == *name))
    };

    let kept = cursors
      .iter()
      .map(|cursor| {
        let old = self
          .screens
          .iter()
          .find(|screen| screen.monitor == cursor.monitor)?;
        remap(old.shown)
      })
      .collect::<Vec<_>>();
    let selected = remap(self.selected());
    let hover = self.hover.and_then(remap);
    let drag_target =
      self.drag.and_then(|drag| drag.target).and_then(remap);

    for (cursor, kept) in cursors.iter_mut().zip(kept) {
      if let Some(shown) = kept {
        cursor.shown = shown;
      }
    }

    let monitor = self.screens.get(self.active).map(|s| s.monitor);
    self.active = selected
      .and_then(|index| {
        cursors
          .iter()
          .position(|screen| screen.cards.contains(&index))
      })
      .or_else(|| {
        cursors
          .iter()
          .position(|screen| Some(screen.monitor) == monitor)
      })
      .or_else(|| screens.iter().position(|screen| screen.is_focused))
      .unwrap_or(0);
    self.screens = cursors;
    self.hover = hover;

    let current = self.current_match();
    self.matches = find_matches(&self.query, &new);
    self.match_index = current
      .and_then(|hwnd| self.matches.iter().position(|m| m.hwnd == hwnd))
      .or_else(|| (!self.matches.is_empty()).then_some(0));

    let exists = |hwnd: isize| find(&new, hwnd).is_some();

    if self.selected_window.is_some_and(|hwnd| !exists(hwnd)) {
      self.selected_window = None;
    }

    if self.carried.is_some_and(|hwnd| !exists(hwnd)) {
      self.carried = None;
      self.mode = Mode::Spaces;
    }

    if let Some(drag) = &mut self.drag {
      if exists(drag.hwnd) {
        drag.target = drag_target;
      } else {
        self.drag = None;
        self.press = None;
      }
    }
  }

  /// Window lifted by the mouse or the keyboard, if any.
  pub fn floating(&self) -> Option<isize> {
    self.drag.map(|drag| drag.hwnd).or(self.carried)
  }

  /// Workspace the floating window would land on.
  fn drop_target(&self) -> Option<usize> {
    match &self.drag {
      Some(drag) => drag.target,
      None => (self.mode == Mode::Carrying).then(|| self.selected()),
    }
  }

  /// Moves the keyboard to `screen`, onto the workspace it shows. Returns
  /// whether it moved.
  pub fn activate(&mut self, screen: usize) -> bool {
    let shown = self
      .screens
      .get(screen)
      .filter(|cursor| {
        screen != self.active && cursor.cards.contains(&cursor.shown)
      })
      .map(|cursor| cursor.shown);

    if let Some(shown) = shown {
      self.select(shown);
    }
    shown.is_some()
  }

  /// Shows workspace `index` on its screen, leaving the keyboard where it
  /// is: e.g. the one the overview zooms into there as it closes.
  pub fn show(&mut self, index: usize) {
    match self.screen_of(index) {
      Some(screen) if screen == self.active => {
        self.select(index);
      }
      Some(screen) => self.set_shown(screen, index),
      None => {}
    }
  }

  /// Acts on `key`: a typed character goes to the search, and any other
  /// key does its command.
  pub fn key(
    &mut self,
    key: Key,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    self.picked_by = PickedBy::Other;
    let command = Command::of(key);

    // Any key closes the shortcut sheet; its own and `Escape` do nothing
    // more.
    if std::mem::take(&mut self.shows_shortcuts)
      && matches!(command, Some(Command::ShowShortcuts | Command::Cancel))
    {
      return None;
    }

    if self.settings_cursor.is_some() {
      return self.settings_key(key);
    }

    // A hint's letter picks its window.
    if let Key::Alt(letter) = key {
      let hint = self
        .hints(workspaces)
        .into_iter()
        .find(|(_, l)| *l == letter);
      if let Some((hwnd, _)) = hint {
        self.mode = Mode::Windows;
        self.selected_window = Some(hwnd);
        return self.enter(workspaces);
      }
    }

    match key {
      Key::Text(text) => {
        self.type_text(text, workspaces);
        None
      }
      // A space only ever comes between the words of a query.
      Key::Space if self.is_searching() => {
        self.type_text(' ', workspaces);
        None
      }
      _ => self.run(command?, workspaces),
    }
  }

  /// Notes that `modifier` was held as it opened, e.g. the `Alt` of the
  /// keybinding that did.
  pub fn opened_holding(&mut self, modifier: Option<Modifier>) {
    self.opener = modifier.map(|modifier| (modifier, self.selection()));
  }

  fn selection(&self) -> Selection {
    (self.selected(), self.mode, self.selected_window)
  }

  /// Follows `modifier` going down (`is_fresh` if newly pressed rather
  /// than held) or up. Letting go of the one held since it opened picks,
  /// as `Enter` does, once the selection moved and `release_picks` is on;
  /// until then it shows no hints nor peeks, as Alt+Tab does.
  pub fn modifier(
    &mut self,
    modifier: Modifier,
    is_down: bool,
    is_fresh: bool,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    // Pressed anew, the opening one was let go of before the overview had
    // the keyboard to see it.
    if is_fresh && self.opener.is_some_and(|(held, _)| held == modifier) {
      self.opener = None;
    }

    if let Some((_, at)) =
      self.opener.filter(|(held, _)| *held == modifier)
    {
      if is_down {
        return None;
      }
      self.opener = None;
      let picks = ExposeKeys::of(self.shown_layout()).release_picks
        && at != self.selection();
      return if picks { self.enter(workspaces) } else { None };
    }

    let keys = ExposeKeys::of(self.shown_layout());
    match modifier {
      Modifier::Alt => self.shows_hints = is_down && keys.hints,
      Modifier::Ctrl => self.is_peeking = is_down && keys.peek,
      Modifier::Shift | Modifier::Win => {}
    }
    None
  }

  /// The letter on each window of the selected workspace while `Alt`
  /// shows hints: in reading order, a search's matches first.
  pub fn hints(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> Vec<(isize, char)> {
    if !self.shows_hints || !self.shown_layout().has_scene() {
      return Vec::new();
    }
    let is_match =
      |hwnd: &isize| self.matches.iter().any(|m| m.hwnd == *hwnd);
    let (matched, rest): (Vec<_>, Vec<_>) = self
      .nav(workspaces)
      .iter()
      .map(|(hwnd, _)| *hwnd)
      .partition(is_match);
    matched
      .into_iter()
      .chain(rest)
      .zip(HINT_LETTERS.chars())
      .collect()
  }

  /// Window the scene enlarges while `Ctrl` is held.
  pub fn peeked(&self) -> Option<isize> {
    let is_on = self.is_peeking && self.shown_layout().has_scene();
    self
      .selected_window
      .filter(|_| is_on && self.mode == Mode::Windows)
  }

  /// Acts on `input`, a keybinding of the WM's pressed while the overview
  /// has the keyboard, as on the key of its own that does the same.
  pub fn input(
    &mut self,
    input: &OverviewInput,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    self.picked_by = PickedBy::Other;
    self.shows_shortcuts = false;

    let command = match input {
      OverviewInput::FollowFocus => {
        self.follow_focus(workspaces);
        return None;
      }
      OverviewInput::FocusWorkspace(name) => {
        let monitor = self.monitor_for(name, workspaces);
        return self.go_to(name.clone(), monitor, workspaces);
      }
      OverviewInput::MoveToWorkspace(name) => {
        let monitor = self.monitor_for(name, workspaces);
        return self.send_to(name.clone(), monitor, workspaces);
      }
      OverviewInput::FocusSpecialWorkspace => Command::Special,
      OverviewInput::MoveToSpecialWorkspace => Command::SendToSpecial,
      OverviewInput::NextWorkspace | OverviewInput::PreviousWorkspace => {
        self.wheel(*input == OverviewInput::NextWorkspace, workspaces);
        return None;
      }
      OverviewInput::CloseWindow => Command::CloseWindow,
    };

    self.run(command, workspaces)
  }

  /// What the WM's own keybindings act on: the picked window, or else the
  /// selected workspace. None while carrying a window, or on a workspace
  /// yet to be made.
  pub fn pick(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewPick> {
    let selected = self.selected();
    let monitor = self.monitor_of(Some(selected));

    match (self.mode, self.selected_window) {
      (Mode::Carrying, _) => None,
      (Mode::Windows, Some(hwnd)) => {
        Some(OverviewPick::Window { hwnd, monitor })
      }
      _ => workspaces
        .get(selected)
        .filter(|workspace| !workspace.is_new)
        .map(|workspace| OverviewPick::Workspace {
          name: workspace.name.clone(),
          monitor,
        }),
    }
  }

  /// Puts the selection on the WM's focus: its window, or else its
  /// workspace. A window being carried or dragged keeps it.
  fn follow_focus(&mut self, workspaces: &[OverviewWorkspace]) {
    if self.mode == Mode::Carrying || self.drag.is_some() {
      return;
    }

    let focus = &self.wm_focus;
    let window = focus.window.and_then(|hwnd| {
      let card =
        self.card_where(focus.monitor, workspaces, |workspace| {
          workspace.window(hwnd).is_some()
        })?;
      Some((card, hwnd))
    });
    let workspace = || {
      let name = focus.workspace.as_ref()?;
      self.card_where(focus.monitor, workspaces, |workspace| {
        workspace.name == *name
      })
    };

    if let Some((card, hwnd)) = window {
      self.select(card);
      self.mode = Mode::Windows;
      self.selected_window = Some(hwnd);
    } else if let Some(card) = workspace() {
      self.select(card);
      self.mode = Mode::Spaces;
      self.selected_window = None;
    }
  }

  /// What closing without a pick does: back to where the WM's focus was
  /// as it opened, if it moved since (e.g. with a keybinding of the WM's).
  /// Changes to windows stay: one moved off that workspace or minimized
  /// meanwhile isn't gone back to, only its workspace.
  pub fn cancel(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> OverviewAction {
    let start = &self.start_focus;
    let (Some(name), Some(start_monitor)) =
      (&start.workspace, start.monitor)
    else {
      return OverviewAction::Cancel;
    };
    if self.wm_focus == *start {
      return OverviewAction::Cancel;
    }

    let card = self.card_where(start.monitor, workspaces, |workspace| {
      workspace.name == *name
    });
    let monitor =
      card.map_or(start_monitor, |card| self.monitor_of(Some(card)));
    let window = start.window.filter(|hwnd| {
      card
        .and_then(|card| workspaces.get(card)?.window(*hwnd))
        .is_some_and(|window| !window.is_minimized)
    });

    match window {
      Some(hwnd) => OverviewAction::FocusWindow { hwnd, monitor },
      None => OverviewAction::FocusWorkspace {
        name: name.clone(),
        monitor,
      },
    }
  }

  /// The first card that `is_it`: on `monitor`'s screen if one is there,
  /// as the special workspace has a card on every screen.
  fn card_where(
    &self,
    monitor: Option<u128>,
    workspaces: &[OverviewWorkspace],
    is_it: impl Fn(&OverviewWorkspace) -> bool,
  ) -> Option<usize> {
    let matches =
      |index: &usize| workspaces.get(*index).is_some_and(&is_it);

    self
      .screens
      .iter()
      .find(|screen| Some(screen.monitor) == monitor)
      .map_or(0..0, |screen| screen.cards.clone())
      .find(matches)
      .or_else(|| (0..workspaces.len()).find(matches))
  }

  /// Carries out `command`. During a search, the keys that move the
  /// cursor go through its matches instead, and those that step back
  /// take the query back first.
  fn run(
    &mut self,
    command: Command,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    if self.is_searching() && self.run_in_search(command, workspaces) {
      return None;
    }

    match command {
      Command::Cancel => return Some(self.cancel(workspaces)),
      Command::ShowShortcuts => self.shows_shortcuts = true,
      Command::ShowSettings => {
        self.settings_cursor = Some(SettingsCursor::default());
        self.sync_settings(self.settings.clone());
      }
      Command::CloseWindow => {
        let hwnd =
          self.selected_window.filter(|_| self.mode == Mode::Windows);
        if let Some(hwnd) = hwnd {
          self.selected_window = None;
          return Some(OverviewAction::CloseWindow(hwnd));
        }
      }
      Command::Next => {
        self.layout = self.layout.step(&self.layouts, false);
      }
      Command::Previous => {
        self.layout = self.layout.step(&self.layouts, true);
      }
      Command::Space => return self.space(workspaces),
      Command::ClearSearch => {}
      Command::Back => match self.mode {
        Mode::Carrying => {
          self.carried = None;
          self.mode = Mode::Windows;
        }
        Mode::Windows => {
          self.mode = Mode::Spaces;
          self.selected_window = None;
        }
        Mode::Spaces => {}
      },
      Command::Move(toward) => self.arrow(toward, workspaces),
      Command::First => self.edge(false, workspaces),
      Command::Last => self.edge(true, workspaces),
      Command::Enter => return self.enter(workspaces),
      Command::Workspace(digit) => {
        let (name, monitor) = self.digit_workspace(digit, workspaces)?;
        return self.go_to(name, monitor, workspaces);
      }
      Command::SendToWorkspace(digit) => {
        let (name, monitor) = self.digit_workspace(digit, workspaces)?;
        return self.send_to(name, monitor, workspaces);
      }
      Command::Special => {
        let (name, monitor) = self.special_workspace(workspaces)?;
        return self.go_to(name, monitor, workspaces);
      }
      Command::SendToSpecial => {
        let (name, monitor) = self.special_workspace(workspaces)?;
        return self.send_to(name, monitor, workspaces);
      }
      Command::SendAlong(is_next) => {
        return self.send_along(is_next, workspaces);
      }
    }

    None
  }

  /// Does what `command` does to a search, if that is something else
  /// during one. Returns whether it was.
  fn run_in_search(
    &mut self,
    command: Command,
    workspaces: &[OverviewWorkspace],
  ) -> bool {
    match command {
      // The pick stays on the match gone to.
      Command::Cancel | Command::ClearSearch => self.end_search(),
      Command::Back => {
        self.query.pop();
        self.follow_search(workspaces);
      }
      Command::Next | Command::Move(Toward::Down | Toward::Right) => {
        self.goto_match(1);
      }
      Command::Previous | Command::Move(Toward::Up | Toward::Left) => {
        self.goto_match(-1);
      }
      Command::First => {
        self.goto_nth_match(0);
      }
      Command::Last => {
        self.goto_nth_match(self.matches.len().saturating_sub(1));
      }
      // Never the workspace the cursor happens to be on.
      Command::Enter if self.matches.is_empty() => {}
      // On the match the list is on, wherever the view is: go there
      // first, then carry on as ever.
      Command::Enter
      | Command::CloseWindow
      | Command::SendToWorkspace(_)
      | Command::SendToSpecial
      | Command::SendAlong(_) => {
        if let Some(index) = self.match_position() {
          self.goto_nth_match(index);
        }
        return false;
      }
      _ => return false,
    }

    true
  }

  /// Name and monitor of the workspace digit key `digit` stands for.
  fn digit_workspace(
    &self,
    digit: u8,
    workspaces: &[OverviewWorkspace],
  ) -> Option<(String, u128)> {
    let name = digit_target(
      digit,
      workspaces,
      self.active_cards(),
      &self.digit_workspaces,
    )?;
    let monitor = self.monitor_for(&name, workspaces);
    Some((name, monitor))
  }

  /// Name and monitor of the special workspace, as carded on the screen
  /// with the keyboard.
  fn special_workspace(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<(String, u128)> {
    let special = self
      .active_cards()
      .find(|index| is_special(workspaces, *index))?;
    let name = workspaces.get(special)?.name.clone();
    Some((name, self.monitor_of(Some(special))))
  }

  /// Switches to workspace `name`, picked on `monitor`'s screen, or drops
  /// the carried window there.
  fn go_to(
    &mut self,
    name: String,
    monitor: u128,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    if self.mode == Mode::Carrying {
      return self.send_to(name, monitor, workspaces);
    }
    Some(OverviewAction::FocusWorkspace { name, monitor })
  }

  /// Sends the picked window to workspace `name`, picked on `monitor`'s
  /// screen, or drops the carried one there. There is none to send while
  /// browsing workspaces.
  fn send_to(
    &mut self,
    name: String,
    monitor: u128,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    match self.mode {
      Mode::Spaces => None,
      Mode::Windows => {
        let hwnd = self.selected_window?;
        self.send(hwnd, name, monitor, workspaces)
      }
      Mode::Carrying => {
        let action = self
          .carried
          .and_then(|hwnd| move_action(hwnd, name, monitor, workspaces));
        self.put_down();
        action
      }
    }
  }

  /// Sends the picked or carried window to the workspace after the
  /// selected one on its screen (before it, unless `is_next`), the
  /// special one aside, and selects it there.
  fn send_along(
    &mut self,
    is_next: bool,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    let hwnd = match self.mode {
      Mode::Spaces => return None,
      Mode::Windows => self.selected_window?,
      Mode::Carrying => self.carried?,
    };
    let selected = self.selected();
    let cards = self.active_cards();
    let target = if is_next {
      (selected + 1..cards.end)
        .find(|&index| !is_special(workspaces, index))
    } else {
      (cards.start..selected)
        .rev()
        .find(|&index| !is_special(workspaces, index))
    }?;

    let name = workspaces.get(target)?.name.clone();
    let monitor = self.monitor_of(Some(target));
    let action = move_action(hwnd, name, monitor, workspaces)?;
    if self.mode == Mode::Carrying {
      self.put_down();
    }
    self.select(target);
    self.mode = Mode::Windows;
    self.selected_window = Some(hwnd);
    Some(action)
  }

  /// Whether a search is on, which typed characters and the keys that
  /// move the cursor then go to.
  pub fn is_searching(&self) -> bool {
    !self.query.is_empty()
  }

  /// The layout as the screens show it now: a grid's lifts the selected
  /// workspace's windows into a scene while searching.
  pub fn shown_layout(&self) -> OverviewLayoutMode {
    self.layout.shown(self.is_searching())
  }

  /// Types `text` into the search, which goes to its best match.
  fn type_text(&mut self, text: char, workspaces: &[OverviewWorkspace]) {
    self.query.push(text);
    self.follow_search(workspaces);
  }

  /// Finds the matches of the query as it is now and puts the list on the
  /// best, leaving the view where it is.
  fn follow_search(&mut self, workspaces: &[OverviewWorkspace]) {
    self.matches = find_matches(&self.query, workspaces);
    self.match_index = (!self.matches.is_empty()).then_some(0);
  }

  /// Ends the search, leaving the cursor where it is.
  fn end_search(&mut self) {
    self.query.clear();
    self.matches.clear();
    self.match_index = None;
  }

  /// Looks inside the selected workspace, lifts the selected window, or
  /// drops the carried one.
  fn space(
    &mut self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    match self.mode {
      Mode::Spaces => {
        self.enter_windows(workspaces);
        None
      }
      Mode::Windows => {
        if self
          .selected_window
          .is_some_and(|hwnd| find(workspaces, hwnd).is_some())
        {
          self.carried = self.selected_window;
          self.mode = Mode::Carrying;
        }
        None
      }
      Mode::Carrying => self.drop_carried(workspaces),
    }
  }

  fn enter(
    &mut self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    let selected = self.selected();
    let monitor = self.monitor_of(Some(selected));

    match self.mode {
      Mode::Carrying => self.drop_carried(workspaces),
      Mode::Windows if self.selected_window.is_some() => self
        .selected_window
        .map(|hwnd| OverviewAction::FocusWindow { hwnd, monitor }),
      _ => workspaces.get(selected).map(|workspace| {
        OverviewAction::FocusWorkspace {
          name: workspace.name.clone(),
          monitor,
        }
      }),
    }
  }

  fn drop_carried(
    &mut self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    let selected = self.selected();
    let action = self.carried.and_then(|hwnd| {
      let to = workspaces.get(selected)?;
      let monitor = self.monitor_of(Some(selected));
      move_action(hwnd, to.name.clone(), monitor, workspaces)
    });

    self.put_down();
    action
  }

  /// Ends carrying, back to browsing workspaces.
  fn put_down(&mut self) {
    self.mode = Mode::Spaces;
    self.carried = None;
    self.selected_window = None;
    self.end_search();
  }

  /// Sends the picked window `hwnd` to workspace `name`, and moves the
  /// cursor on to its neighbour so the rest can be sorted in a row.
  fn send(
    &mut self,
    hwnd: isize,
    name: String,
    monitor: u128,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    let action = move_action(hwnd, name, monitor, workspaces)?;

    let windows = workspaces
      .get(self.selected())
      .map_or_else(Vec::new, ordered);
    let position = windows.iter().position(|window| window.hwnd == hwnd);
    let neighbour = position.and_then(|position| {
      windows
        .get(position + 1)
        .or_else(|| windows.get(position.checked_sub(1)?))
    });

    self.selected_window = neighbour.map(|window| window.hwnd);
    if self.selected_window.is_none() {
      self.mode = Mode::Spaces;
    }
    Some(action)
  }

  /// Selects workspace `index`, moving the keyboard to its screen.
  fn select(&mut self, index: usize) {
    let Some(screen) = self.screen_of(index) else {
      return;
    };

    if index != self.selected() {
      // The window cursor and its windows belong to one workspace.
      self.selected_window = None;
      self.nav.clear();
      if self.mode == Mode::Windows {
        self.mode = Mode::Spaces;
      }
    }

    self.active = screen;
    self.set_shown(screen, index);
  }

  /// Shows workspace `index` on `screen`.
  fn set_shown(&mut self, screen: usize, index: usize) {
    if let Some(cursor) = self.screens.get_mut(screen) {
      cursor.shown = index;
    }
  }

  /// Index of screen `screen`'s first workspace among every screen's.
  pub fn first_card(&self, screen: usize) -> Option<usize> {
    self.screens.get(screen).map(|cursor| cursor.cards.start)
  }

  /// Screen workspace `index` is on.
  fn screen_of(&self, index: usize) -> Option<usize> {
    self
      .screens
      .iter()
      .position(|screen| screen.cards.contains(&index))
  }

  /// Workspaces of the screen with the keyboard.
  fn active_cards(&self) -> Range<usize> {
    self
      .screens
      .get(self.active)
      .map_or(0..0, |screen| screen.cards.clone())
  }

  /// Monitor of the screen workspace `index` is on, or else of the one
  /// with the keyboard.
  fn monitor_of(&self, index: Option<usize>) -> u128 {
    let screen = index
      .and_then(|index| self.screen_of(index))
      .unwrap_or(self.active);
    self.screens.get(screen).map_or(0, |screen| screen.monitor)
  }

  /// Monitor workspace `name` is picked on: the screen with the keyboard
  /// if it has a card for it (as it does for the special workspace), else
  /// the one that has.
  fn monitor_for(
    &self,
    name: &str,
    workspaces: &[OverviewWorkspace],
  ) -> u128 {
    let has_name = |index: &usize| {
      workspaces.get(*index).is_some_and(|w| w.name == name)
    };
    let card = self
      .active_cards()
      .find(has_name)
      .or_else(|| (0..workspaces.len()).find(has_name));

    self.monitor_of(card)
  }

  /// Moves along the workspaces of the screen with the keyboard as an
  /// arrow `toward` does.
  fn step_toward(
    &mut self,
    toward: Toward,
    geometry: Geometry,
    workspaces: &[OverviewWorkspace],
  ) {
    if let Some(index) = self
      .arrow_target(toward, geometry)
      .filter(|index| *index < workspaces.len())
    {
      self.select(index);
    }
  }

  /// Moves along the workspaces of the screen with the keyboard.
  fn step(&mut self, delta: isize, workspaces: &[OverviewWorkspace]) {
    let cards = self.active_cards();
    let target = self
      .selected()
      .checked_add_signed(delta)
      .filter(|index| cards.contains(index) && *index < workspaces.len());

    if let Some(index) = target {
      self.select(index);
    }
  }

  /// The screen next to the one with the keyboard `toward`: of those that
  /// way and lining up with it, the closest, as `focus --direction` finds
  /// the next monitor.
  fn neighbour(&self, toward: Toward) -> Option<usize> {
    let from = &self.screens.get(self.active)?.rect;

    self
      .screens
      .iter()
      .enumerate()
      .filter(|(_, screen)| {
        let rect = &screen.rect;
        match toward {
          Toward::Left => rect.x() < from.x() && rect.y_overlap(from) > 0,
          Toward::Right => rect.x() > from.x() && rect.y_overlap(from) > 0,
          Toward::Up => rect.y() < from.y() && rect.x_overlap(from) > 0,
          Toward::Down => rect.y() > from.y() && rect.x_overlap(from) > 0,
        }
      })
      .min_by_key(|(_, screen)| match toward {
        Toward::Left => -screen.rect.x(),
        Toward::Right => screen.rect.x(),
        Toward::Up => -screen.rect.y(),
        Toward::Down => screen.rect.y(),
      })
      .map(|(index, _)| index)
  }

  /// Goes on to the screen next to this one `toward`: onto the end of its
  /// workspaces nearest this one when they run that way, else onto the
  /// workspace it shows.
  fn cross(&mut self, toward: Toward, workspaces: &[OverviewWorkspace]) {
    let Some(cursor) = self
      .neighbour(toward)
      .and_then(|screen| self.screens.get(screen))
    else {
      return;
    };

    let row = cursor
      .cards
      .clone()
      .filter(|index| *index < workspaces.len())
      .collect::<Vec<_>>();
    let forward = self.geometry().forward;
    let target = if toward == forward {
      row.first().copied()
    } else if toward == forward.opposite() {
      row.last().copied()
    } else {
      Some(cursor.shown)
        .filter(|shown| cursor.cards.contains(shown))
        .or_else(|| row.first().copied())
    };

    if let Some(index) = target {
      self.select(index);
    }
  }

  fn geometry(&self) -> Geometry {
    geometry(self.shown_layout(), self.grid_columns)
  }

  /// Workspace of the screen with the keyboard an arrow `toward` goes to
  /// from the selected one, along its workspaces, if there is one that
  /// way: in a grid, the next one in its row, or the one above or below,
  /// the last one for a short last row.
  fn arrow_target(
    &self,
    toward: Toward,
    geometry: Geometry,
  ) -> Option<usize> {
    let cards = self.active_cards();
    let selected = self.selected();
    let Some(columns) = geometry.columns else {
      return geometry
        .step(toward)
        .and_then(|delta| selected.checked_add_signed(delta))
        .filter(|index| cards.contains(index));
    };

    let count = cards.len();
    let local = selected.checked_sub(cards.start)?;
    let (row, column) = (local / columns, local % columns);
    let target = match toward {
      Toward::Left => local.checked_sub(1).filter(|_| column > 0),
      Toward::Right => Some(local + 1)
        .filter(|next| column + 1 < columns && *next < count),
      Toward::Up => local.checked_sub(columns),
      Toward::Down => (row + 1 < count.div_ceil(columns))
        .then(|| (local + columns).min(count - 1)),
    };
    target.map(|local| cards.start + local)
  }

  /// Moves the cursor to what lies `toward` on screen: a window, a
  /// workspace, in among the selected workspace's windows, or else the
  /// screen that way. With nothing that way, it bumps.
  fn arrow(&mut self, toward: Toward, workspaces: &[OverviewWorkspace]) {
    let before = (self.selected(), self.mode, self.selected_window);
    let geometry = self.geometry();

    if self.mode == Mode::Windows {
      self.move_window_cursor(toward, workspaces);
    } else if geometry.step(toward).is_some() {
      self.step_toward(toward, geometry, workspaces);
    } else if self.mode == Mode::Spaces && geometry.enters(toward) {
      self.enter_windows(workspaces);
    }

    let is_unmoved = |state: &Self| {
      (state.selected(), state.mode, state.selected_window) == before
    };
    if is_unmoved(self) {
      self.cross(toward, workspaces);
    }
    if is_unmoved(self) {
      self.nudge = Some(toward);
    }
  }

  /// Way the last arrow or wheel step found nowhere to go, if it did,
  /// for the screen with the keyboard to bump that way once.
  pub fn take_nudge(&mut self) -> Option<Toward> {
    self.nudge.take()
  }

  /// Moves the window cursor to the nearest window `toward`. Off the
  /// windows' edge, it goes where the layout has the workspaces: back out
  /// to their row, or on to the next one where the windows show on their
  /// cards.
  fn move_window_cursor(
    &mut self,
    toward: Toward,
    workspaces: &[OverviewWorkspace],
  ) {
    let nav = self.nav(workspaces);
    let from = self.selected_window.and_then(|hwnd| {
      nav
        .iter()
        .find(|(other, _)| *other == hwnd)
        .map(|(_, rect)| *rect)
    });

    let next = match from {
      Some(from) => nearest_toward(&nav, &from, toward),
      // E.g. a hidden tab picked by a search: on to the first window.
      None => nav.first().map(|(hwnd, _)| *hwnd),
    };

    let geometry = self.geometry();
    if let Some(hwnd) = next {
      self.selected_window = Some(hwnd);
    } else if geometry.windows == Windows::Apart(toward.opposite()) {
      self.mode = Mode::Spaces;
    } else if geometry.windows == Windows::OnCard
      && geometry.step(toward).is_some()
    {
      self.step_toward(toward, geometry, workspaces);
    }
  }

  /// Looks inside the selected workspace: at the window picked there
  /// last, else the WM's focused window if it is there, else its first
  /// window wholly in view (a scrolling strip's first column may be far
  /// off screen), else its first.
  fn enter_windows(&mut self, workspaces: &[OverviewWorkspace]) {
    let nav = self.nav(workspaces);
    let is_there =
      |hwnd: &isize| nav.iter().any(|(other, _)| other == hwnd);
    let first_in_view = || {
      let workspace = workspaces.get(self.selected())?;
      nav.iter().map(|(hwnd, _)| *hwnd).find(|hwnd| {
        workspace.window(*hwnd).is_some_and(|window| {
          window.on_screen == OverviewOnScreen::Whole
        })
      })
    };
    let hwnd = self
      .selected_window
      .filter(is_there)
      .or_else(|| self.wm_focus.window.filter(is_there))
      .or_else(first_in_view)
      .or_else(|| nav.first().map(|(hwnd, _)| *hwnd));

    let Some(hwnd) = hwnd else {
      return;
    };

    self.mode = Mode::Windows;
    self.selected_window = Some(hwnd);
  }

  /// Where the selected workspace's windows show, first to last: as laid
  /// out, or else where they are on screen.
  fn nav(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> Cow<'_, [(isize, RectF)]> {
    if !self.nav.is_empty() {
      return Cow::Borrowed(&self.nav);
    }

    workspaces
      .get(self.selected())
      .map_or_else(Vec::new, |workspace| {
        ordered(workspace)
          .into_iter()
          .map(|window| (window.hwnd, RectF::from_rect(&window.rect)))
          .collect()
      })
      .into()
  }

  /// Selects the first (or last) workspace of the screen with the
  /// keyboard, or window while picking one.
  fn edge(&mut self, is_last: bool, workspaces: &[OverviewWorkspace]) {
    if self.mode == Mode::Windows {
      let nav = self.nav(workspaces);
      let window = if is_last { nav.last() } else { nav.first() };
      if let Some(hwnd) = window.map(|(hwnd, _)| *hwnd) {
        self.selected_window = Some(hwnd);
      }
    } else {
      let cards = self.active_cards();
      let last = cards.end.min(workspaces.len()).checked_sub(1);
      let index = if is_last { last } else { Some(cards.start) };
      if let Some(index) = index.filter(|index| cards.contains(index)) {
        self.select(index);
      }
    }
  }

  /// Which match the search's list is on.
  fn match_position(&self) -> Option<usize> {
    self.match_index.filter(|index| *index < self.matches.len())
  }

  /// Window the search's list is on.
  pub fn current_match(&self) -> Option<isize> {
    self
      .match_position()
      .and_then(|index| self.matches.get(index))
      .map(|found| found.hwnd)
  }

  /// Selects the match `delta` on from the one the list is on, around the
  /// ends, or the first (or last) when it is on none. Returns whether
  /// there was a match.
  fn goto_match(&mut self, delta: isize) -> bool {
    let Ok(len) = isize::try_from(self.matches.len()) else {
      return false;
    };
    if len == 0 {
      return false;
    }

    let next = match self.match_position() {
      Some(index) => isize::try_from(index)
        .unwrap_or(0)
        .saturating_add(delta)
        .rem_euclid(len),
      None if delta > 0 => 0,
      None => len - 1,
    };

    self.goto_nth_match(usize::try_from(next).unwrap_or(0))
  }

  /// Selects match `index`, on whichever screen it is, as the arrows
  /// would have: its workspace, and its window in it. Returns whether
  /// there is one.
  fn goto_nth_match(&mut self, index: usize) -> bool {
    let Some(found) = self.matches.get(index).copied() else {
      return false;
    };

    self.match_index = Some(index);
    self.select(found.workspace);

    // While carrying, a search only aims the drop; selecting the match
    // would make the space bar pick it up instead.
    if self.mode != Mode::Carrying {
      self.mode = Mode::Windows;
      self.selected_window = Some(found.hwnd);
    }
    true
  }

  pub fn mouse_down(&mut self, position: (f32, f32), hit: Hit) {
    self.press = Some(Press { position, hit });
  }

  /// Closes the window under the cursor, unless one is being dragged.
  pub fn middle_click(&self, hit: Hit) -> Option<OverviewAction> {
    if self.drag.is_some() {
      return None;
    }
    hit.window.map(OverviewAction::CloseWindow)
  }

  /// Tracks hover, and a press turning into a drag. Returns whether
  /// anything changed.
  pub fn mouse_move(
    &mut self,
    position: (f32, f32),
    hit: Hit,
    is_left_down: bool,
  ) -> bool {
    let mut changed = self.hover != hit.workspace;
    self.hover = hit.workspace;
    self.hover_control = hit.control;

    // Pointing at a row of the search box puts the list on it.
    if let Some(Control::Result(hwnd)) = hit.control {
      if let Some(index) =
        self.matches.iter().position(|found| found.hwnd == hwnd)
      {
        changed |= self.match_index != Some(index);
        self.match_index = Some(index);
      }
    }

    // Pointing at a window of the shown workspace picks it, as the arrows
    // would.
    let pointed = hit.window.filter(|_| {
      hit.workspace == Some(self.selected())
        && self.mode != Mode::Carrying
        && !is_left_down
    });
    if let Some(hwnd) = pointed {
      if self.mode != Mode::Windows || self.selected_window != Some(hwnd) {
        self.mode = Mode::Windows;
        self.selected_window = Some(hwnd);
        self.picked_by = PickedBy::Mouse;
        changed = true;
      }
    }

    // Pointing at a match puts the list on it too, wherever it shows, e.g.
    // gathered from another workspace by the exposé's search.
    let pointed_match = hit
      .window
      .filter(|_| self.mode != Mode::Carrying && !is_left_down)
      .and_then(|hwnd| self.matches.iter().position(|m| m.hwnd == hwnd));
    if let Some(index) = pointed_match {
      changed |= self.match_index != Some(index);
      self.match_index = Some(index);
    }

    let pressed_window = self
      .press
      .filter(|_| is_left_down)
      .and_then(|press| press.hit.window.map(|hwnd| (press, hwnd)));

    let Some((press, hwnd)) = pressed_window else {
      return changed;
    };

    if self.drag.is_none() {
      let travel = (position.0 - press.position.0).abs()
        + (position.1 - press.position.1).abs();
      if travel < self.drag_threshold {
        return changed;
      }
    }

    self.drag = Some(Drag {
      hwnd,
      position,
      target: hit.workspace,
      point: hit.point,
    });
    true
  }

  /// Ends a click or a drag.
  pub fn mouse_up(
    &mut self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<OverviewAction> {
    let press = self.press.take()?;

    // Dropped where it is, or on nothing: no move.
    if let Some(drag) = self.drag.take() {
      return drag.target.and_then(|index| {
        let to = workspaces.get(index)?;
        let monitor = self.monitor_of(Some(index));
        match place_point(&drag, index, workspaces) {
          Some((x, y)) => Some(OverviewAction::PlaceWindow {
            hwnd: drag.hwnd,
            workspace: to.name.clone(),
            monitor,
            point: Point { x, y },
          }),
          None => {
            move_action(drag.hwnd, to.name.clone(), monitor, workspaces)
          }
        }
      });
    }

    // A click anywhere closes the shortcut sheet, and does nothing more.
    let showed_shortcuts = std::mem::take(&mut self.shows_shortcuts);
    match press.hit.control {
      Some(Control::Shortcuts) => {
        self.shows_shortcuts = !showed_shortcuts;
        return None;
      }
      // Typing goes to the field as it is.
      Some(Control::Search) => return None,
      Some(Control::Close(hwnd)) => {
        return Some(OverviewAction::CloseWindow(hwnd));
      }
      Some(Control::Setting(part)) => return self.click_setting(part),
      Some(Control::Result(hwnd)) => {
        let workspace = self
          .matches
          .iter()
          .find(|found| found.hwnd == hwnd)
          .map(|found| found.workspace)
          .or_else(|| find(workspaces, hwnd).map(|(index, _)| index));
        return Some(OverviewAction::FocusWindow {
          hwnd,
          monitor: self.monitor_of(workspace),
        });
      }
      _ if showed_shortcuts => return None,
      None => {}
    }

    match press.hit {
      Hit {
        window: Some(hwnd),
        workspace,
        ..
      } => Some(OverviewAction::FocusWindow {
        hwnd,
        monitor: self.monitor_of(workspace),
      }),
      Hit {
        workspace: Some(index),
        ..
      } => {
        self.select(index);
        workspaces.get(index).map(|workspace| {
          OverviewAction::FocusWorkspace {
            name: workspace.name.clone(),
            monitor: self.monitor_of(Some(index)),
          }
        })
      }
      Hit { .. } => Some(self.cancel(workspaces)),
    }
  }

  /// Selects the next (or previous) workspace of the screen with the
  /// keyboard.
  pub fn wheel(
    &mut self,
    is_down: bool,
    workspaces: &[OverviewWorkspace],
  ) {
    let before = self.selected();
    self.step(if is_down { 1 } else { -1 }, workspaces);

    if self.selected() == before {
      let forward = self.geometry().forward;
      self.nudge =
        Some(if is_down { forward } else { forward.opposite() });
    }
  }

  /// Notes that the strip was panned by the mouse, which then keeps it
  /// where it is panned to rather than on the picked window.
  pub fn pan(&mut self) {
    self.picked_by = PickedBy::Mouse;
  }

  /// Workspace held down by the left button, until it is let go of or
  /// dragged from.
  fn pressed(&self) -> Option<usize> {
    self
      .press
      .filter(|press| press.hit.control.is_none() && self.drag.is_none())
      .and_then(|press| press.hit.workspace)
  }

  /// Window the dragged window would land beside, and on which side, as
  /// a mouse drag decides: the window under the cursor, on the side of it
  /// nearest the cursor.
  fn drop_beside(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> Option<(isize, Toward)> {
    let drag = self.drag?;
    let (x, y) = place_point(&drag, drag.target?, workspaces)?;
    let point = Point { x, y };

    // Later windows sit above earlier ones, e.g. floating over tiling.
    let window = workspaces
      .get(drag.target?)?
      .windows
      .iter()
      .rev()
      .filter(|window| {
        window.hwnd != drag.hwnd
          && !window.is_minimized
          && !window.is_hidden_tab
      })
      .find(|window| window.rect.contains_point(&point))?;

    let rect = &window.rect;
    let center = rect.center_point();
    let (dx, dy) = (x - center.x, y - center.y);
    let side = if dx.abs() > dy.abs() {
      if dx > 0 {
        Toward::Right
      } else {
        Toward::Left
      }
    } else if dy > 0 {
      Toward::Down
    } else {
      Toward::Up
    };

    Some((window.hwnd, side))
  }

  pub fn mouse_leave(&mut self) {
    self.hover = None;
    self.hover_control = None;
  }

  /// What `screen` shows of the interaction, in its own card indices.
  pub fn focus(
    &self,
    screen: usize,
    workspaces: &[OverviewWorkspace],
  ) -> ScreenFocus {
    let Some(cursor) = self.screens.get(screen) else {
      return ScreenFocus::default();
    };

    let local = |index: usize| {
      cursor
        .cards
        .contains(&index)
        .then(|| index - cursor.cards.start)
    };
    let is_active = screen == self.active;

    ScreenFocus {
      layout: self.shown_layout(),
      is_active,
      mode: if is_active { self.mode } else { Mode::Spaces },
      selected: local(cursor.shown).unwrap_or(0),
      selected_window: self.selected_window.filter(|_| is_active),
      hover: self.hover.and_then(local),
      pressed: self.pressed().and_then(local),
      floating: self.floating(),
      drop: self.drop_target().and_then(local),
      drop_beside: self.drop_beside(workspaces),
      is_dragging: self.drag.is_some(),
      keeps_window_in_view: self.picked_by != PickedBy::Mouse,
      marks_keyboard: is_active && self.screens.len() > 1,
      query: self.query.clone(),
      matches: self.matches.iter().map(|found| found.hwnd).collect(),
      search: self.search_field(workspaces),
      search_current: self.current_match().and_then(|hwnd| {
        let index =
          self.matches.iter().find(|m| m.hwnd == hwnd)?.workspace;
        Some((local(index)?, hwnd))
      }),
      shortcuts: (is_active && self.shows_shortcuts)
        .then(|| self.shortcuts()),
      settings: self.settings_focus().filter(|_| is_active),
      hints: if is_active {
        self.hints(workspaces)
      } else {
        Vec::new()
      },
      peeked: self.peeked().filter(|_| is_active),
    }
  }

  /// Layout the settings panel lists the settings of, while it is open:
  /// the one shown.
  pub fn settings_layout(&self) -> Option<usize> {
    self.settings_cursor.map(|_| self.layout.index)
  }

  /// Takes in the settings panel's contents of a new frame, keeping the
  /// selection on its setting while listed, else about where it was.
  pub fn sync_settings(
    &mut self,
    settings: Option<Arc<OverviewSettings>>,
  ) {
    if let (Some(cursor), Some(settings)) =
      (&mut self.settings_cursor, &settings)
    {
      let last = settings.row_count().saturating_sub(1);
      cursor.index = cursor
        .id
        .and_then(|id| settings.index_of(id))
        .unwrap_or(cursor.index.min(last));
      cursor.id = settings.row(cursor.index).map(|row| row.id);
    }
    self.settings = settings;
  }

  /// The settings panel as the screen with the keyboard shows it, once
  /// open with its contents.
  fn settings_focus(&self) -> Option<SettingsFocus> {
    Some(SettingsFocus {
      settings: self.settings.clone()?,
      selected: self.settings_cursor?.index,
    })
  }

  /// Selects row `index` of the settings panel, or the nearest one.
  fn select_setting(&mut self, index: isize) {
    let (Some(cursor), Some(settings)) =
      (&mut self.settings_cursor, &self.settings)
    else {
      return;
    };
    let last = settings.row_count().saturating_sub(1);
    cursor.index = usize::try_from(index).unwrap_or(0).min(last);
    cursor.id = settings.row(cursor.index).map(|row| row.id);
  }

  /// Selects the settings panel's next row, or the one before unless
  /// `is_down`, for a turn of the wheel over it.
  pub fn wheel_settings(&mut self, is_down: bool) {
    let Some(cursor) = self.settings_cursor else {
      return;
    };
    let index = isize::try_from(cursor.index).unwrap_or(0);
    self.select_setting(if is_down { index + 1 } else { index - 1 });
  }

  /// Changes the selected setting by `steps`.
  fn step_setting(&self, steps: i32) -> Option<OverviewAction> {
    let id = self.settings_cursor?.id?;
    Some(OverviewAction::Settings(OverviewSettingsAction::Step {
      id,
      steps,
    }))
  }

  /// Acts on `key` while the settings panel is open: it takes every key,
  /// typing included, but those going through the layouts, whose
  /// settings it then lists.
  fn settings_key(&mut self, key: Key) -> Option<OverviewAction> {
    let index = self
      .settings_cursor
      .map_or(0, |cursor| isize::try_from(cursor.index).unwrap_or(0));
    let settings_action = |action: OverviewSettingsAction| {
      Some(OverviewAction::Settings(action))
    };

    match key {
      Key::F2 | Key::Escape => self.settings_cursor = None,
      Key::Up => self.select_setting(index - 1),
      Key::Down => self.select_setting(index + 1),
      Key::Home => self.select_setting(0),
      Key::End => self.select_setting(isize::MAX),
      Key::Left => return self.step_setting(-1),
      Key::Right | Key::Space => return self.step_setting(1),
      Key::ShiftLeft => return self.step_setting(-COARSE_STEPS),
      Key::ShiftRight => return self.step_setting(COARSE_STEPS),
      Key::Enter => return settings_action(OverviewSettingsAction::Save),
      Key::Backspace => {
        let id = self.settings_cursor?.id?;
        return settings_action(OverviewSettingsAction::Revert(id));
      }
      Key::CtrlBackspace => {
        return settings_action(OverviewSettingsAction::RevertAll);
      }
      Key::Tab => self.layout = self.layout.step(&self.layouts, false),
      Key::BackTab => self.layout = self.layout.step(&self.layouts, true),
      _ => {}
    }
    None
  }

  /// Acts on a click on `part` of the settings panel.
  fn click_setting(
    &mut self,
    part: SettingsPart,
  ) -> Option<OverviewAction> {
    match part {
      SettingsPart::Row(index) => {
        self.select_setting(isize::try_from(index).unwrap_or(isize::MAX));
        None
      }
      SettingsPart::Arrow(is_forward) => {
        self.step_setting(if is_forward { 1 } else { -1 })
      }
      SettingsPart::Panel => None,
    }
  }

  /// What `Tab` goes on to, for the shortcut sheet.
  fn next_layout_label(&self) -> String {
    let next = self.layout.step(&self.layouts, false);
    self.layouts.get(next.index).map_or_else(
      || "next layout".to_string(),
      |named| format!("{} layout", named.name),
    )
  }

  /// The search every screen shows: the query, and a page of the
  /// matches holding the one the list is on.
  pub fn search_field(
    &self,
    workspaces: &[OverviewWorkspace],
  ) -> SearchField {
    let current = self.match_position();
    let lists =
      self.is_searching() && !self.shown_layout().shows_matches_in_scene();
    let first =
      current.map_or(0, |index| (index + 1).saturating_sub(MAX_RESULTS));
    let results = self
      .matches
      .iter()
      .skip(first)
      .take(if lists { MAX_RESULTS } else { 0 })
      .filter_map(|found| {
        let workspace = workspaces.get(found.workspace)?;
        let window = workspace.window(found.hwnd)?;
        Some(SearchResult {
          hwnd: found.hwnd,
          title: window.title.clone(),
          process_name: window.process_name.clone(),
          workspace: if workspace.label.is_empty() {
            workspace.name.clone()
          } else {
            workspace.label.clone()
          },
        })
      })
      .collect();

    SearchField {
      query: self.query.clone(),
      hits: self.matches.len(),
      current,
      results,
      first,
      lists,
    }
  }

  /// The keyboard shortcuts of every step, with the arrows `layout` goes
  /// by.
  pub fn shortcuts(&self) -> Vec<ShortcutGroup> {
    let geometry = self.geometry();
    let workspace_arrows = if geometry.columns.is_some() {
      joined_labels(Toward::ALL.map(Command::Move))
    } else {
      joined_labels(
        [geometry.forward.opposite(), geometry.forward].map(Command::Move),
      )
    };
    let window_arrows = joined_labels(Toward::ALL.map(Command::Move));
    // The arrows into the windows too.
    let look_inside = joined_labels(
      std::iter::once(Command::Space).chain(
        Toward::ALL
          .into_iter()
          .filter(|toward| geometry.enters(*toward))
          .map(Command::Move),
      ),
    );
    let send = format!(
      "{} {}",
      Command::SendToWorkspace(1).label(),
      Command::SendToSpecial.label()
    );
    let send_along = format!(
      "{} {}",
      Command::SendAlong(false).label(),
      Command::SendAlong(true).label()
    );
    let matches =
      format!("{} {}", Command::Next.label(), Command::Previous.label());

    let windows = vec![
      Shortcut::new(&look_inside, "look inside"),
      Shortcut::new(&window_arrows, "pick a window"),
      Shortcut::new(&Command::Enter.label(), "go to it"),
      Shortcut::new(WM_KEYBINDINGS, "act on it"),
      Shortcut::new(&Command::CloseWindow.label(), "close it"),
      Shortcut::new(&send, "send it there"),
      Shortcut::new(&send_along, "send it along"),
      Shortcut::new(&Command::Back.label(), "back"),
    ];

    vec![
      ShortcutGroup {
        title: "Workspaces",
        shortcuts: vec![
          Shortcut::new(&workspace_arrows, "select"),
          Shortcut::new(&Command::Workspace(1).label(), "go to one"),
          Shortcut::new(&Command::Special.label(), "special"),
          Shortcut::new(&Command::Enter.label(), "go there"),
          Shortcut::new(&Command::Next.label(), &self.next_layout_label()),
          Shortcut::new(&Command::ShowSettings.label(), "settings"),
          Shortcut::new(&Command::Cancel.label(), "close"),
        ],
      },
      ShortcutGroup {
        title: "Windows",
        shortcuts: windows,
      },
      ShortcutGroup {
        title: "Carrying",
        shortcuts: vec![
          Shortcut::new(&Command::Space.label(), "lift / drop"),
          Shortcut::new(&workspace_arrows, "pick a workspace"),
          Shortcut::new(&send, "drop on that one"),
          Shortcut::new(&Command::Back.label(), "put it down"),
        ],
      },
      ShortcutGroup {
        title: "Search",
        shortcuts: vec![
          Shortcut::new("A\u{2013}Z", "type to search"),
          Shortcut::new(&matches, "step and show"),
          Shortcut::new(&Command::Enter.label(), "go to the match"),
          Shortcut::new(&Command::Back.label(), "erase"),
          Shortcut::new(&Command::Cancel.label(), "clear"),
          Shortcut::new(
            &Command::ClearSearch.label(),
            "clear, staying open",
          ),
        ],
      },
    ]
  }
}

/// The interaction as one screen shows it, in that screen's own card
/// indices.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct ScreenFocus {
  pub layout: OverviewLayoutMode,

  /// Whether the keyboard is on this screen.
  pub is_active: bool,

  /// Where the keyboard is in the flow, while it is on this screen; else
  /// browsing.
  pub mode: Mode,

  /// Workspace it shows.
  pub selected: usize,

  /// Window picked on it.
  pub selected_window: Option<isize>,

  /// Workspace under the cursor.
  pub hover: Option<usize>,

  /// Workspace held down by the left button.
  pub pressed: Option<usize>,

  /// Window lifted by the mouse or the keyboard, from whichever screen.
  pub floating: Option<isize>,

  /// Workspace the floating window would land on.
  pub drop: Option<usize>,

  /// Window a dragged window would land beside, and on which side of it.
  pub drop_beside: Option<(isize, Toward)>,

  /// Whether a window is dragged, over whichever screen.
  pub is_dragging: bool,

  /// Whether the stack pans the picked window's strip to keep it in
  /// view: not for one pointed at, which would slide away under the
  /// cursor.
  pub keeps_window_in_view: bool,

  /// Whether it marks that the keyboard is on it, as one of several
  /// screens.
  pub marks_keyboard: bool,

  /// Search query, whose matches show on every screen.
  pub query: String,

  /// Windows matching `query`, as the search counts and lists them.
  pub matches: Vec<isize>,

  /// The search field.
  pub search: SearchField,

  /// The match the search's list is on, if on this screen: its card and
  /// window.
  pub search_current: Option<(usize, isize)>,

  /// The keyboard shortcuts, while their sheet is open on this screen.
  pub shortcuts: Option<Vec<ShortcutGroup>>,

  /// The settings panel, while it is open on this screen.
  pub settings: Option<SettingsFocus>,

  /// The exposé's hints, while `Alt` shows them on this screen: each
  /// window's letter.
  pub hints: Vec<(isize, char)>,

  /// Window the exposé enlarges while `Ctrl` is held.
  pub peeked: Option<isize>,
}

impl ScreenFocus {
  /// Whether `window` matches the search query.
  pub fn is_match(&self, window: &OverviewWindow) -> bool {
    self.matches.contains(&window.hwnd)
  }
}

/// A cursor per screen, each on its displayed workspace.
fn cursors(screens: &[OverviewScreen]) -> Vec<ScreenCursor> {
  let mut start = 0;

  screens
    .iter()
    .map(|screen| {
      let cards = start..start + screen.workspaces.len();
      start = cards.end;
      let shown = cards.start
        + screen
          .workspaces
          .iter()
          .position(|workspace| workspace.is_displayed)
          .unwrap_or(0);

      ScreenCursor {
        monitor: screen.id,
        rect: screen.rect.clone(),
        cards,
        shown,
      }
    })
    .collect()
}

/// Every screen's workspaces, screen after screen, as the interaction
/// indexes them.
pub(crate) fn all_workspaces(
  screens: &[OverviewScreen],
) -> Vec<OverviewWorkspace> {
  screens
    .iter()
    .flat_map(|screen| screen.workspaces.iter().cloned())
    .collect()
}

/// The special workspace's card its windows count on: the one displayed
/// on its screen, if any is, else the first.
fn home_special(workspaces: &[OverviewWorkspace]) -> Option<usize> {
  let specials = || {
    workspaces
      .iter()
      .enumerate()
      .filter(|(_, workspace)| workspace.is_special)
  };

  specials()
    .find(|(_, workspace)| workspace.is_displayed)
    .or_else(|| specials().next())
    .map(|(index, _)| index)
}

/// The windows matching `query` on every screen, best first, then in
/// order. The special workspace's windows count once, on the screen
/// showing it if any does, else on the first.
///
/// Letters in order only count while no window holds the query as typed:
/// beside real matches they are noise ("tea" finding "Timesheet
/// calendar").
fn find_matches(
  query: &str,
  workspaces: &[OverviewWorkspace],
) -> Vec<Match> {
  if query.is_empty() {
    return Vec::new();
  }

  let special = home_special(workspaces);
  let query = query.to_lowercase();

  let mut matches = workspaces
    .iter()
    .enumerate()
    .filter(|(index, workspace)| {
      !workspace.is_special || Some(*index) == special
    })
    .flat_map(|(index, workspace)| {
      let unshown = workspace
        .windows
        .iter()
        .filter(|window| window.is_minimized || window.is_hidden_tab);
      let query = &query;
      ordered(workspace).into_iter().chain(unshown).filter_map(
        move |window| {
          let score = lowercase_match_score(window, query)?;
          let found = Match {
            workspace: index,
            hwnd: window.hwnd,
          };
          Some((score, found))
        },
      )
    })
    .collect::<Vec<_>>();

  if matches.iter().any(|(score, _)| *score < LOOSE_MATCH) {
    matches.retain(|(score, _)| *score < LOOSE_MATCH);
  }
  matches.sort_by_key(|(score, _)| *score);
  matches.into_iter().map(|(_, found)| found).collect()
}

/// Where a layout puts things on screen, which the arrows go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
  /// Way its workspaces run, first to last.
  forward: Toward,

  /// Where the selected workspace's windows show.
  windows: Windows,

  /// Columns its workspaces wrap at, in a grid: every arrow goes along
  /// them, up and down by a row.
  columns: Option<usize>,
}

/// Where a layout shows the selected workspace's windows, for the arrows
/// to go in among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Windows {
  /// Apart from the workspaces, that way from them: that arrow goes in,
  /// and the opposite one off their edge goes back out.
  Apart(Toward),

  /// On the workspace's card: either arrow across the workspaces goes in,
  /// and one along them off the windows' edge goes on to the next.
  OnCard,
}

impl Geometry {
  /// How many workspaces on an arrow `toward` goes, if it runs along
  /// them.
  fn step(self, toward: Toward) -> Option<isize> {
    if let Some(columns) = self.columns {
      let row = isize::try_from(columns).unwrap_or(isize::MAX);
      return Some(match toward {
        Toward::Left => -1,
        Toward::Right => 1,
        Toward::Up => -row,
        Toward::Down => row,
      });
    }
    if toward == self.forward {
      Some(1)
    } else if toward == self.forward.opposite() {
      Some(-1)
    } else {
      None
    }
  }

  /// Whether an arrow `toward` goes from the selected workspace in among
  /// its windows.
  fn enters(self, toward: Toward) -> bool {
    match self.windows {
      Windows::Apart(way) => toward == way,
      Windows::OnCard => self.step(toward).is_none(),
    }
  }
}

/// How the arrows go in `layout`: along its row of previews, its list or
/// its grid of `grid_columns` (one row until laid out), and from the row
/// into the windows.
fn geometry(
  layout: OverviewLayoutMode,
  grid_columns: Option<usize>,
) -> Geometry {
  let workspaces = layout.layout.workspaces;
  if layout.is_grid() {
    return Geometry {
      forward: Toward::Right,
      windows: Windows::OnCard,
      columns: Some(grid_columns.unwrap_or(usize::MAX).max(1)),
    };
  }
  if workspaces.is_list() {
    let forward = match workspaces.direction() {
      OverviewStackDirection::Vertical => Toward::Down,
      OverviewStackDirection::Horizontal => Toward::Right,
    };
    return Geometry {
      forward,
      windows: Windows::OnCard,
      columns: None,
    };
  }
  let side = workspaces.side();
  let (forward, windows) = match side {
    OverviewRowSide::Top => (Toward::Right, Toward::Down),
    OverviewRowSide::Bottom => (Toward::Right, Toward::Up),
    OverviewRowSide::Left => (Toward::Down, Toward::Right),
    OverviewRowSide::Right => (Toward::Down, Toward::Left),
  };
  Geometry {
    forward,
    windows: Windows::Apart(windows),
    columns: None,
  }
}

/// The window in `nav` nearest `from`, `toward`: of those whose middle
/// lies that way and that line up with `from` or lie within 45 degrees of
/// it, the closest, sideways distance counting more for those not lined
/// up.
fn nearest_toward(
  nav: &[(isize, RectF)],
  from: &RectF,
  toward: Toward,
) -> Option<isize> {
  let (from_x, from_y) = from.center();

  nav
    .iter()
    .filter_map(|(hwnd, rect)| {
      let (x, y) = rect.center();
      let lines_up_across =
        rect.y < from.bottom() && rect.bottom() > from.y;
      let lines_up_down = rect.x < from.right() && rect.right() > from.x;

      let (along, across, lines_up) = match toward {
        Toward::Left => (from_x - x, (y - from_y).abs(), lines_up_across),
        Toward::Right => (x - from_x, (y - from_y).abs(), lines_up_across),
        Toward::Up => (from_y - y, (x - from_x).abs(), lines_up_down),
        Toward::Down => (y - from_y, (x - from_x).abs(), lines_up_down),
      };

      (along > 0.5 && (lines_up || across <= along)).then(|| {
        let weight = if lines_up { 0.25 } else { 2.0 };
        (*hwnd, along + across * weight)
      })
    })
    .min_by(|(_, a), (_, b)| a.total_cmp(b))
    .map(|(hwnd, _)| hwnd)
}

/// Shown windows of `workspace` in on-screen order, left to right: not
/// minimized, and of a stack only its shown tab.
fn ordered(workspace: &OverviewWorkspace) -> Vec<&OverviewWindow> {
  let mut windows = workspace
    .windows
    .iter()
    .filter(|window| {
      !window.is_minimized
        && !window.is_hidden_tab
        && window.rect.width() > 0
    })
    .collect::<Vec<_>>();

  windows.sort_by_key(|window| (window.rect.left, window.rect.top));
  windows
}

/// Moves window `hwnd` to workspace `name`, picked on `monitor`'s screen,
/// unless it is already there.
/// Where in workspace `index` a window dragged as `drag` is placed, as
/// a mouse drag of it to there would: `None` if it only moves there, onto
/// the special workspace (whose card shows it wherever it is summoned),
/// or is dropped onto itself.
fn place_point(
  drag: &Drag,
  index: usize,
  workspaces: &[OverviewWorkspace],
) -> Option<(i32, i32)> {
  let (x, y) = drag.point?;
  let workspace = workspaces
    .get(index)
    .filter(|_| !is_special(workspaces, index))?;
  let is_on_itself = workspace.windows.iter().any(|window| {
    window.hwnd == drag.hwnd && window.rect.contains_point(&Point { x, y })
  });

  (!is_on_itself).then_some((x, y))
}

fn move_action(
  hwnd: isize,
  name: String,
  monitor: u128,
  workspaces: &[OverviewWorkspace],
) -> Option<OverviewAction> {
  let (from, _) = find(workspaces, hwnd)?;
  let is_there = workspaces
    .get(from)
    .is_some_and(|workspace| workspace.name == name);

  (!is_there).then_some(OverviewAction::MoveWindow {
    hwnd,
    workspace: name,
    monitor,
  })
}

/// Name of the workspace digit key `digit` stands for, 0 being the tenth:
/// the one named after it when workspaces are numbered, whether it has a
/// card on any screen or is one of `others`, else the one at its position
/// among `cards` (not counting the special workspace's, which `-` goes
/// to).
fn digit_target(
  digit: u8,
  workspaces: &[OverviewWorkspace],
  cards: Range<usize>,
  others: &[String],
) -> Option<String> {
  let number = if digit == 0 { 10 } else { usize::from(digit) };
  let is_numbered = !others.is_empty()
    || workspaces
      .iter()
      .any(|workspace| workspace.name.parse::<usize>().is_ok());

  if !is_numbered {
    return workspaces
      .get(cards)?
      .iter()
      .filter(|workspace| !workspace.is_special)
      .nth(number - 1)
      .map(|workspace| workspace.name.clone());
  }

  workspaces
    .iter()
    .map(|workspace| &workspace.name)
    .chain(others)
    .find(|name| name.parse::<usize>() == Ok(number))
    .cloned()
}

/// The workspace index and window with handle `hwnd`.
fn find(
  workspaces: &[OverviewWorkspace],
  hwnd: isize,
) -> Option<(usize, &OverviewWindow)> {
  workspaces
    .iter()
    .enumerate()
    .find_map(|(index, workspace)| {
      workspace
        .windows
        .iter()
        .find(|window| window.hwnd == hwnd)
        .map(|window| (index, window))
    })
}

/// Where `query`, in lower case, sits in the window's title or process
/// name, lower being better; `None` when it is in neither.
fn lowercase_match_score(
  window: &OverviewWindow,
  query: &str,
) -> Option<usize> {
  [&window.title, &window.process_name]
    .into_iter()
    .filter_map(|text| text_score(&text.to_lowercase(), query))
    .min()
}

/// Score of a match by letters in order with gaps, which ranks after
/// every exact one.
const LOOSE_MATCH: usize = 1 << 16;

/// Where `query` sits in `text`, lower being better: an exact match at
/// its position, else its letters in order with gaps (e.g. "vsc" in
/// "visual studio code"), the tighter the better. `None` for neither.
fn text_score(text: &str, query: &str) -> Option<usize> {
  if let Some(at) = text.find(query) {
    return Some(at);
  }

  let mut letters = text.char_indices();
  let mut span: Option<(usize, usize)> = None;
  for wanted in query.chars() {
    let (at, _) = letters.find(|(_, letter)| *letter == wanted)?;
    span = Some(span.map_or((at, at), |(first, _)| (first, at)));
  }
  span.map(|(first, last)| LOOSE_MATCH + (last - first))
}

/// Whether card `index` is the special workspace's.
fn is_special(workspaces: &[OverviewWorkspace], index: usize) -> bool {
  workspaces
    .get(index)
    .is_some_and(|workspace| workspace.is_special)
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use super::{
    all_workspaces, find_matches, text_score, Control, Hit, Interaction,
    Key, Mode, Modifier, SearchField, Toward, WmFocus, BINDINGS,
    LOOSE_MATCH, MAX_RESULTS,
  };
  use crate::{
    overview::{
      layout::RectF,
      settings::{
        OverviewSettingGroup, OverviewSettingId, OverviewSettingRow,
        OverviewSettings, OverviewSettingsAction, SettingsPart,
      },
    },
    OverviewAction, OverviewExposeHints, OverviewExposeSearch,
    OverviewInput, OverviewLayoutMode, OverviewNamedLayout,
    OverviewOnScreen, OverviewPeekKey, OverviewPick, OverviewRowSide,
    OverviewScreen, OverviewWindow, OverviewWindows, OverviewWorkspace,
    OverviewWorkspaces, Point, Rect,
  };

  /// ID of the monitor of the screen most tests have.
  const MONITOR: u128 = 1;

  /// A screen of monitor `id` showing `workspaces`.
  fn screen(
    id: u128,
    workspaces: Vec<OverviewWorkspace>,
  ) -> OverviewScreen {
    OverviewScreen {
      id,
      workspaces,
      ..OverviewScreen::default()
    }
  }

  /// The interaction of a single screen showing `workspaces`.
  fn single(
    workspaces: &[OverviewWorkspace],
    layout: OverviewLayoutMode,
  ) -> Interaction {
    let mut state = Interaction::new(
      &[screen(MONITOR, workspaces.to_vec())],
      layout,
      6.0,
    );
    state.layouts = OverviewNamedLayout::presets();
    state
  }

  fn focus_workspace(name: &str) -> OverviewAction {
    OverviewAction::FocusWorkspace {
      name: name.to_string(),
      monitor: MONITOR,
    }
  }

  fn focus_window(hwnd: isize) -> OverviewAction {
    OverviewAction::FocusWindow {
      hwnd,
      monitor: MONITOR,
    }
  }

  fn window(hwnd: isize, title: &str, rect: Rect) -> OverviewWindow {
    OverviewWindow {
      hwnd,
      title: title.to_string(),
      process_name: format!("{title}.exe"),
      rect,
      is_tiling: true,
      is_minimized: false,
      is_hidden_tab: false,
      on_screen: OverviewOnScreen::Whole,
      opacity: u8::MAX,
      overlays: Vec::new(),
      border: None,
    }
  }

  /// Workspace "1" with two side-by-side windows, "2" focused with one,
  /// "3" with none.
  fn workspaces() -> Vec<OverviewWorkspace> {
    vec![
      OverviewWorkspace {
        windows: vec![
          window(12, "Editor", Rect::from_xy(960, 0, 960, 1000)),
          window(11, "Terminal", Rect::from_xy(0, 0, 960, 1000)),
        ],
        ..card("1")
      },
      OverviewWorkspace {
        is_displayed: true,
        windows: vec![window(
          21,
          "Browser",
          Rect::from_xy(0, 0, 1920, 1000),
        )],
        ..card("2")
      },
      card("3"),
    ]
  }

  /// An empty card for workspace `name`.
  fn card(name: &str) -> OverviewWorkspace {
    OverviewWorkspace {
      name: name.to_string(),
      label: name.to_string(),
      content_rect: Rect::from_xy(0, 0, 1920, 1000),
      ..OverviewWorkspace::default()
    }
  }

  fn interaction() -> Interaction {
    single(&workspaces(), OverviewLayoutMode::activities())
  }

  fn press(
    state: &mut Interaction,
    keys: &[Key],
  ) -> Option<OverviewAction> {
    let workspaces = workspaces();
    keys
      .iter()
      .fold(None, |_, key| state.key(*key, &workspaces))
  }

  /// The keys that type `text`.
  fn typed(text: &str) -> Vec<Key> {
    text
      .chars()
      .map(|text| {
        if text == ' ' {
          Key::Space
        } else {
          Key::Text(text)
        }
      })
      .collect()
  }

  #[test]
  fn starts_on_the_focused_workspace() {
    assert_eq!(interaction().selected(), 1);
  }

  #[test]
  fn no_command_is_on_a_key_that_types() {
    for (command, keys) in BINDINGS {
      assert!(
        keys.iter().all(|key| !matches!(key, Key::Text(_))),
        "{command:?} is on a typed character"
      );
    }
  }

  #[test]
  fn no_key_is_bound_twice() {
    for (index, (_, keys)) in BINDINGS.iter().enumerate() {
      for key in *keys {
        assert!(
          BINDINGS[index + 1..]
            .iter()
            .all(|(_, later)| !later.contains(key)),
          "{key:?} is bound twice"
        );
      }
    }
  }

  #[test]
  fn the_shortcut_sheet_shows_the_bound_keys() {
    let keys = interaction()
      .shortcuts()
      .into_iter()
      .map(|group| {
        group
          .shortcuts
          .into_iter()
          .map(|shortcut| shortcut.key)
          .collect::<Vec<_>>()
      })
      .collect::<Vec<_>>();

    assert_eq!(
      keys,
      [
        vec![
          "\u{2190}\u{2192}",
          "Alt+1\u{2013}9",
          "Alt+-",
          "\u{23ce}",
          "Tab",
          "F2",
          "Esc"
        ],
        vec![
          "Space\u{2193}",
          "\u{2190}\u{2191}\u{2193}\u{2192}",
          "\u{23ce}",
          "Keybindings",
          "Del",
          "Alt+\u{21e7}1\u{2013}9 Alt+\u{21e7}-",
          "\u{21e7}\u{2190} \u{21e7}\u{2192}",
          "\u{232b}",
        ],
        vec![
          "Space",
          "\u{2190}\u{2192}",
          "Alt+\u{21e7}1\u{2013}9 Alt+\u{21e7}-",
          "\u{232b}"
        ],
        vec![
          "A\u{2013}Z",
          "Tab \u{21e7}Tab",
          "\u{23ce}",
          "\u{232b}",
          "Esc",
          "Ctrl+\u{232b}"
        ],
      ]
    );
  }

  #[test]
  fn arrows_step_through_workspaces_and_stop_at_the_ends() {
    let mut state = interaction();

    press(&mut state, &[Key::Left, Key::Left]);
    assert_eq!(state.selected(), 0);

    press(&mut state, &[Key::Right, Key::Right, Key::Right]);
    assert_eq!(state.selected(), 2);

    press(&mut state, &[Key::Home]);
    assert_eq!(state.selected(), 0);
  }

  #[test]
  fn enter_switches_to_the_selected_workspace() {
    let mut state = interaction();

    assert_eq!(
      press(&mut state, &[Key::Left, Key::Enter]),
      Some(focus_workspace("1"))
    );
  }

  #[test]
  fn digits_switch_straight_to_a_workspace() {
    let mut state = interaction();

    assert_eq!(
      press(&mut state, &[Key::Alt('3')]),
      Some(focus_workspace("3"))
    );
    assert_eq!(press(&mut state, &[Key::Alt('9')]), None);
  }

  #[test]
  fn digits_go_by_name_when_workspaces_are_numbered() {
    let mut workspaces = workspaces();
    workspaces.remove(1);
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    assert_eq!(
      state.key(Key::Alt('3'), &workspaces),
      Some(focus_workspace("3"))
    );
    assert_eq!(state.key(Key::Alt('2'), &workspaces), None, "not shown");
  }

  #[test]
  fn digits_go_by_position_when_workspaces_are_named() {
    let mut workspaces = workspaces();
    for (workspace, name) in
      workspaces.iter_mut().zip(["web", "code", "chat"])
    {
      workspace.name = name.to_string();
    }
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    assert_eq!(
      state.key(Key::Alt('1'), &workspaces),
      Some(focus_workspace("web"))
    );
  }

  #[test]
  fn digits_reach_workspaces_without_a_card() {
    let mut state = interaction();
    state.digit_workspaces = vec!["5".to_string()];

    assert_eq!(
      press(&mut state, &[Key::Alt('5')]),
      Some(focus_workspace("5"))
    );
    assert_eq!(press(&mut state, &[Key::Alt('6')]), None);
    assert_eq!(
      press(&mut state, &[Key::Space, Key::AltShift('5')]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "5".to_string(),
        monitor: MONITOR,
      })
    );
  }

  #[test]
  fn shifted_digits_send_the_picked_window_and_move_on() {
    let mut state = interaction();
    assert_eq!(
      press(&mut state, &[Key::AltShift('3')]),
      None,
      "no window to send while browsing"
    );
    press(&mut state, &[Key::Left, Key::Space]);

    assert_eq!(
      press(&mut state, &[Key::AltShift('1')]),
      None,
      "already on workspace 1"
    );
    assert_eq!(
      press(&mut state, &[Key::AltShift('3')]),
      Some(OverviewAction::MoveWindow {
        hwnd: 11,
        workspace: "3".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.selected_window, Some(12), "next window picked");

    // A plain digit chord still goes there, whatever is picked.
    assert_eq!(
      press(&mut state, &[Key::Alt('3')]),
      Some(focus_workspace("3"))
    );
  }

  /// Shift and an arrow send the picked window to the workspace beside
  /// its own, selected there, and do nothing past the last one.
  #[test]
  fn shifted_arrows_send_the_picked_window_along_and_follow_it() {
    let mut state = interaction();
    assert_eq!(press(&mut state, &[Key::ShiftRight]), None, "browsing");

    press(&mut state, &[Key::Left, Key::Space]);
    assert_eq!(state.selected_window, Some(11));
    assert_eq!(
      press(&mut state, &[Key::ShiftRight]),
      Some(OverviewAction::MoveWindow {
        hwnd: 11,
        workspace: "2".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(state.selected(), 1);
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.selected_window, Some(11), "follows it");

    let mut state = interaction();
    press(&mut state, &[Key::Left, Key::Space]);
    assert_eq!(press(&mut state, &[Key::ShiftLeft]), None, "the first");
    assert_eq!(state.selected(), 0);
  }

  #[test]
  fn digits_drop_a_carried_window() {
    for digit in [Key::Alt('1'), Key::AltShift('1')] {
      let mut state = interaction();

      assert_eq!(
        press(&mut state, &[Key::Space, Key::Space, digit]),
        Some(OverviewAction::MoveWindow {
          hwnd: 21,
          workspace: "1".to_string(),
          monitor: MONITOR,
        })
      );
      assert_eq!(state.mode, Mode::Spaces);
      assert_eq!(state.carried, None);
    }
  }

  #[test]
  fn a_new_workspace_is_picked_like_any_other() {
    let mut workspaces = workspaces();
    workspaces.push(OverviewWorkspace {
      is_new: true,
      ..card("4")
    });
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    let mut press = |keys: &[Key]| {
      keys
        .iter()
        .fold(None, |_, key| state.key(*key, &workspaces))
    };

    assert_eq!(
      press(&[Key::Space, Key::Space, Key::End, Key::Space]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "4".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(press(&[Key::End, Key::Enter]), Some(focus_workspace("4")));
  }

  #[test]
  fn hidden_tabs_are_skipped_but_found() {
    let mut workspaces = workspaces();
    workspaces[0].windows.push(OverviewWindow {
      is_hidden_tab: true,
      ..window(13, "Docs", Rect::from_xy(0, 0, 960, 1000))
    });
    let mut state = single(&workspaces, OverviewLayoutMode::activities());
    let press = |state: &mut Interaction, keys: &[Key]| {
      keys
        .iter()
        .fold(None, |_, key| state.key(*key, &workspaces))
    };

    press(&mut state, &[Key::Left, Key::Space, Key::Right, Key::Right]);
    assert_eq!(
      state.selected_window,
      Some(12),
      "steps over the hidden tab"
    );

    press(&mut state, &[Key::Backspace]);
    press(&mut state, &typed("docs"));
    assert_eq!(
      press(&mut state, &[Key::Enter]),
      Some(focus_window(13)),
      "search finds it"
    );
  }

  #[test]
  fn windows_are_picked_in_on_screen_order() {
    let mut state = interaction();

    press(&mut state, &[Key::Left, Key::Space]);
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.selected_window, Some(11), "left window first");

    press(&mut state, &[Key::Right, Key::Right]);
    assert_eq!(state.selected_window, Some(12));

    assert_eq!(press(&mut state, &[Key::Enter]), Some(focus_window(12)));
  }

  #[test]
  fn home_and_end_pick_the_outer_windows_while_picking() {
    let mut state = interaction();

    press(&mut state, &[Key::Left, Key::Space, Key::End]);
    assert_eq!(state.selected(), 0);
    assert_eq!(state.selected_window, Some(12));

    press(&mut state, &[Key::Home]);
    assert_eq!(state.selected_window, Some(11));
  }

  #[test]
  fn tab_goes_through_every_layout() {
    let mut state = interaction();
    let mut seen = vec![state.layout];
    for key in [Key::Tab, Key::Tab, Key::Tab, Key::BackTab] {
      press(&mut state, &[key]);
      seen.push(state.layout);
    }

    assert_eq!(
      seen,
      vec![
        OverviewLayoutMode::activities(),
        OverviewLayoutMode::stack(),
        OverviewLayoutMode::expose(),
        OverviewLayoutMode::activities(),
        OverviewLayoutMode::expose(),
      ]
    );
  }

  #[test]
  fn looking_inside_keeps_the_layout() {
    for layout in OverviewLayoutMode::all() {
      let mut state = single(&workspaces(), layout);
      assert_eq!(state.mode, Mode::Spaces);
      press(&mut state, &[Key::Space]);
      assert_eq!(state.mode, Mode::Windows);
      assert_eq!(state.layout, layout);
    }
  }

  #[test]
  fn arrows_go_to_the_nearest_window_where_windows_show() {
    let mut state =
      single(&workspaces(), OverviewLayoutMode::activities());
    state.mode = Mode::Windows;

    // Laid out as two rows: 1 2 3 over 4 5.
    state.nav = vec![
      (1, RectF::new(0.0, 0.0, 100.0, 100.0)),
      (2, RectF::new(120.0, 10.0, 100.0, 80.0)),
      (3, RectF::new(240.0, 0.0, 100.0, 100.0)),
      (4, RectF::new(60.0, 140.0, 100.0, 100.0)),
      (5, RectF::new(180.0, 140.0, 100.0, 100.0)),
    ];
    state.selected_window = Some(1);
    let mut walk = |key: Key| {
      state.key(key, &workspaces());
      state.selected_window
    };

    assert_eq!(walk(Key::Right), Some(2));
    assert_eq!(walk(Key::Right), Some(3));
    assert_eq!(walk(Key::Right), Some(3), "nothing further right");
    assert_eq!(walk(Key::Down), Some(5));
    assert_eq!(walk(Key::Left), Some(4));
    assert_eq!(walk(Key::Up), Some(1));
    assert_eq!(walk(Key::End), Some(5));
    assert_eq!(walk(Key::Home), Some(1));
  }

  #[test]
  fn the_activities_go_down_into_windows_and_back_up() {
    let mut state =
      single(&workspaces(), OverviewLayoutMode::activities());

    // Down into the shown workspace's windows, up to the workspaces, along
    // them, and down again.
    press(&mut state, &[Key::Down]);
    assert_eq!(state.mode, Mode::Windows);
    press(&mut state, &[Key::Up]);
    assert_eq!(state.mode, Mode::Spaces);
    press(&mut state, &[Key::Left, Key::Down]);
    assert_eq!(state.selected(), 0);
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.selected_window, Some(11), "its first window");

    assert_eq!(
      press(&mut state, &[Key::Right, Key::Enter]),
      Some(focus_window(12))
    );
  }

  /// An exposé with every key option on, on the first workspace, whose
  /// windows are 11 (left) and 12 (right).
  fn expose_with_keys() -> Interaction {
    let mut state = single(&workspaces(), OverviewLayoutMode::expose());
    state.layout.layout.letter_hints = OverviewExposeHints::Alt;
    state.layout.layout.enlarge_key = OverviewPeekKey::Ctrl;
    state.layout.layout.pick_on_release = true;
    press(&mut state, &[Key::Left]);
    state
  }

  /// Holding `Alt` letters the windows in reading order; `Alt` + a letter
  /// picks its window. Letting go hides them.
  #[test]
  fn alt_shows_hints_that_pick_their_window() {
    let workspaces = workspaces();
    let mut state = expose_with_keys();
    assert!(state.hints(&workspaces).is_empty());

    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert_eq!(state.hints(&workspaces), vec![(11, 'a'), (12, 's')]);
    assert_eq!(
      press(&mut state, &[Key::Alt('s')]),
      Some(focus_window(12))
    );

    let mut state = expose_with_keys();
    state.modifier(Modifier::Alt, true, true, &workspaces);
    state.modifier(Modifier::Alt, false, false, &workspaces);
    assert!(state.hints(&workspaces).is_empty());
    // Not a hint's letter: as without hints.
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert_eq!(press(&mut state, &[Key::Alt('z')]), None);

    // On laid-out windows too, but not on a list's cards; only when on.
    let mut state = expose_with_keys();
    state.layout.layout.windows = OverviewWindows::Normal;
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert_eq!(state.hints(&workspaces), vec![(11, 'a'), (12, 's')]);
    let mut state = expose_with_keys();
    state.layout.layout.workspaces = OverviewWorkspaces::Vertical;
    state.layout.layout.windows = OverviewWindows::Normal;
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert!(state.hints(&workspaces).is_empty());
    let mut state = expose_with_keys();
    state.layout.layout.letter_hints = OverviewExposeHints::Off;
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert!(state.hints(&workspaces).is_empty());
  }

  /// A search's matches get the first letters.
  #[test]
  fn hints_letter_matches_first() {
    let workspaces = workspaces();
    let mut state = expose_with_keys();
    press(&mut state, &[Key::Text('e'), Key::Text('d')]);
    state.modifier(Modifier::Alt, true, true, &workspaces);
    let hints = state.hints(&workspaces);
    assert_eq!(hints.first(), Some(&(12, 'a')), "{hints:?}");
  }

  /// Opened by `Alt` + a key, the held `Alt` shows no hints; letting go
  /// of it picks once the selection moved, as Alt+Tab does, and not if
  /// it didn't. After that, `Alt` shows hints again.
  #[test]
  fn letting_go_of_the_opening_modifier_picks_once_moved() {
    let workspaces = workspaces();
    let mut state = expose_with_keys();
    state.opened_holding(Some(Modifier::Alt));
    state.modifier(Modifier::Alt, true, false, &workspaces);
    assert!(state.hints(&workspaces).is_empty(), "still the opener's");
    assert_eq!(
      state.modifier(Modifier::Alt, false, false, &workspaces),
      None
    );
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert!(!state.hints(&workspaces).is_empty());

    let mut state = expose_with_keys();
    state.opened_holding(Some(Modifier::Alt));
    press(&mut state, &[Key::Down, Key::Right]);
    assert_eq!(
      state.modifier(Modifier::Alt, false, false, &workspaces),
      Some(focus_window(12))
    );

    // In any layout, a list of workspaces too.
    let mut state = expose_with_keys();
    state.layout = OverviewLayoutMode::stack();
    state.layout.layout.pick_on_release = true;
    state.opened_holding(Some(Modifier::Alt));
    press(&mut state, &[Key::Down]);
    assert!(state
      .modifier(Modifier::Alt, false, false, &workspaces)
      .is_some());

    // Off, letting go only ends the hold.
    let mut state = expose_with_keys();
    state.layout.layout.pick_on_release = false;
    state.opened_holding(Some(Modifier::Alt));
    press(&mut state, &[Key::Down]);
    assert_eq!(
      state.modifier(Modifier::Alt, false, false, &workspaces),
      None
    );
  }

  /// A fresh press of the opening modifier means it was let go of unseen:
  /// it is a press like any other.
  #[test]
  fn a_fresh_press_ends_the_opening_hold() {
    let workspaces = workspaces();
    let mut state = expose_with_keys();
    state.opened_holding(Some(Modifier::Alt));
    press(&mut state, &[Key::Down]);
    state.modifier(Modifier::Alt, true, true, &workspaces);
    assert!(!state.hints(&workspaces).is_empty());
    assert_eq!(
      state.modifier(Modifier::Alt, false, false, &workspaces),
      None
    );
  }

  /// Holding `Ctrl` peeks at the picked window, and only that.
  #[test]
  fn ctrl_peeks_at_the_picked_window() {
    let workspaces = workspaces();
    let mut state = expose_with_keys();
    state.modifier(Modifier::Ctrl, true, true, &workspaces);
    assert_eq!(state.peeked(), None, "no window picked");

    press(&mut state, &[Key::Down]);
    assert_eq!(state.peeked(), Some(11));
    state.modifier(Modifier::Ctrl, false, false, &workspaces);
    assert_eq!(state.peeked(), None);

    // Laid-out windows peek too.
    state.layout.layout.windows = OverviewWindows::Normal;
    state.modifier(Modifier::Ctrl, true, true, &workspaces);
    assert_eq!(state.peeked(), Some(11));
    state.modifier(Modifier::Ctrl, false, false, &workspaces);

    state.layout.layout.enlarge_key = OverviewPeekKey::None;
    state.modifier(Modifier::Ctrl, true, true, &workspaces);
    assert_eq!(state.peeked(), None);
  }

  /// Wherever the row sits, the arrows along it step through the
  /// workspaces, the one pointing away from it goes into the windows, and
  /// the one back from the windows' edge returns to it.
  #[test]
  fn arrows_follow_the_row_to_any_edge() {
    let key = |toward| match toward {
      Toward::Left => Key::Left,
      Toward::Right => Key::Right,
      Toward::Up => Key::Up,
      Toward::Down => Key::Down,
    };
    let cases = [
      (OverviewRowSide::Top, Toward::Right, Toward::Down),
      (OverviewRowSide::Bottom, Toward::Right, Toward::Up),
      (OverviewRowSide::Left, Toward::Down, Toward::Right),
      (OverviewRowSide::Right, Toward::Down, Toward::Left),
    ];
    for (side, forward, into) in cases {
      for layout in [
        OverviewLayoutMode::activities(),
        OverviewLayoutMode::expose(),
      ] {
        let mut state = single(&workspaces(), layout);
        state.layout.layout.workspaces = match side {
          OverviewRowSide::Top => OverviewWorkspaces::Top,
          OverviewRowSide::Bottom => OverviewWorkspaces::Bottom,
          OverviewRowSide::Left => OverviewWorkspaces::Left,
          OverviewRowSide::Right => OverviewWorkspaces::Right,
        };
        let case = format!("{side:?} in {layout:?}");

        press(&mut state, &[key(forward.opposite())]);
        assert_eq!(state.selected(), 0, "{case}");
        press(&mut state, &[key(forward)]);
        assert_eq!(state.selected(), 1, "{case}");

        // Across the row is no workspace: off the screen, or a bump.
        press(&mut state, &[key(into.opposite())]);
        assert_eq!((state.selected(), state.mode), (1, Mode::Spaces));

        press(&mut state, &[key(into)]);
        assert_eq!(state.mode, Mode::Windows, "{case}");
        assert_eq!(state.selected_window, Some(21), "{case}");
        press(&mut state, &[key(into.opposite())]);
        assert_eq!(state.mode, Mode::Spaces, "back to the row: {case}");
      }
    }
  }

  /// Side by side, the stack goes along with `←` `→`, and `↑` `↓` go in
  /// among the selected workspace's windows.
  #[test]
  fn a_horizontal_stack_goes_along_with_left_and_right() {
    let mut state = single(&workspaces(), OverviewLayoutMode::stack());
    state.layout.layout.workspaces = OverviewWorkspaces::Horizontal;
    press(&mut state, &[Key::Right]);
    assert_eq!(state.selected(), 2);
    press(&mut state, &[Key::Left, Key::Left]);
    assert_eq!(state.selected(), 0);
    press(&mut state, &[Key::Up]);
    assert_eq!((state.selected(), state.mode), (0, Mode::Windows));

    // Off the windows' edge along the stack, on to the next workspace.
    press(&mut state, &[Key::Right, Key::Right]);
    assert_eq!((state.selected(), state.mode), (1, Mode::Spaces));
  }

  /// The stack shows the windows on the cards, so the arrows across it go
  /// in among them: onto the WM's focus there, or else the first in view.
  #[test]
  fn arrows_across_the_stack_go_in_among_the_windows() {
    let mut workspaces = workspaces();
    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    let press = |state: &mut Interaction, keys: &[Key]| {
      for key in keys {
        state.key(*key, &workspaces);
      }
      (state.selected(), state.mode, state.selected_window)
    };

    assert_eq!(
      press(&mut state, &[Key::Up, Key::Right]),
      (0, Mode::Windows, Some(11))
    );
    assert_eq!(
      press(&mut state, &[Key::Right]),
      (0, Mode::Windows, Some(12))
    );

    state.wm_focus.window = Some(12);
    assert_eq!(
      press(&mut state, &[Key::Backspace, Key::Left]),
      (0, Mode::Windows, Some(12)),
      "onto the WM's focus"
    );

    // A strip's first column, cut off at the screen's edge, is passed
    // over.
    workspaces[0].windows[1].on_screen = OverviewOnScreen::Cut;
    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    for key in [Key::Up, Key::Left] {
      state.key(key, &workspaces);
    }
    assert_eq!(state.selected_window, Some(12), "the first in view");

    let look_inside = state
      .shortcuts()
      .into_iter()
      .find(|group| group.title == "Windows")
      .and_then(|group| group.shortcuts.into_iter().next())
      .map(|shortcut| shortcut.key);
    assert_eq!(look_inside.as_deref(), Some("Space\u{2190}\u{2192}"));
  }

  #[test]
  fn the_stack_steps_down_its_column_and_sideways_goes_inside() {
    let workspaces = workspaces();
    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    let mut press = |keys: &[Key]| {
      for key in keys {
        state.key(*key, &workspaces);
      }
      (state.selected(), state.mode, state.selected_window)
    };

    assert_eq!(press(&[Key::Down]), (2, Mode::Spaces, None));
    assert_eq!(press(&[Key::Up, Key::Up]), (0, Mode::Spaces, None));

    // Sideways goes in among a card's windows, as `Space` does.
    assert_eq!(press(&[Key::Right]), (0, Mode::Windows, Some(11)));
    assert_eq!(press(&[Key::Backspace]), (0, Mode::Spaces, None));
    assert_eq!(press(&[Key::Left]), (0, Mode::Windows, Some(11)));
    assert_eq!(press(&[Key::Backspace]), (0, Mode::Spaces, None));

    assert_eq!(press(&[Key::Space]), (0, Mode::Windows, Some(11)));
    assert_eq!(press(&[Key::Right]), (0, Mode::Windows, Some(12)));
    assert_eq!(
      press(&[Key::Right]),
      (0, Mode::Windows, Some(12)),
      "nothing further right"
    );
    assert_eq!(press(&[Key::Left]), (0, Mode::Windows, Some(11)));
    assert_eq!(press(&[Key::Left]), (0, Mode::Windows, Some(11)));
  }

  #[test]
  fn the_stack_leaves_a_workspace_windows_up_and_down() {
    let workspaces = workspaces();
    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    let mut press = |keys: &[Key]| {
      for key in keys {
        state.key(*key, &workspaces);
      }
      (state.selected(), state.mode)
    };

    // Off the windows' bottom edge is the workspace below, and off their
    // top the one above.
    assert_eq!(press(&[Key::Space]), (1, Mode::Windows));
    assert_eq!(press(&[Key::Down]), (2, Mode::Spaces));
    assert_eq!(press(&[Key::Up, Key::Space, Key::Up]), (0, Mode::Spaces));

    // Off the first workspace's, there is nowhere to go.
    assert_eq!(press(&[Key::Space, Key::Up]), (0, Mode::Windows));
    assert_eq!(state.take_nudge(), Some(Toward::Up));
  }

  /// A grid layout, laid out by its screen in `columns` columns.
  fn grid(
    workspaces: &[OverviewWorkspace],
    columns: usize,
  ) -> Interaction {
    let mut layout = OverviewLayoutMode::stack();
    layout.layout.workspaces = OverviewWorkspaces::Grid;
    let mut state = single(workspaces, layout);
    state.grid_columns = Some(columns);
    state
  }

  #[test]
  fn arrows_go_up_down_and_along_rows_of_a_grid() {
    // Seven workspaces in three columns: a short last row of one.
    let workspaces = (1..=7)
      .map(|index| card(&index.to_string()))
      .collect::<Vec<_>>();
    let mut state = grid(&workspaces, 3);
    let mut press = |key: Key| {
      state.key(key, &workspaces);
      (state.selected(), state.take_nudge())
    };

    assert_eq!(press(Key::Right), (1, None));
    assert_eq!(press(Key::Down), (4, None));
    // Down into the short last row lands on its one workspace.
    assert_eq!(press(Key::Right), (5, None));
    assert_eq!(press(Key::Down), (6, None));
    assert_eq!(press(Key::Up), (3, None));
    // Rows don't wrap: off a row's end it bumps.
    assert_eq!(press(Key::Left), (3, Some(Toward::Left)));
    assert_eq!(press(Key::Up), (0, None));
    assert_eq!(press(Key::Up), (0, Some(Toward::Up)));
  }

  #[test]
  fn a_grid_lifts_its_windows_into_a_scene_while_searching() {
    let workspaces = workspaces();
    let mut state = grid(&workspaces, 3);
    assert!(!state.focus(0, &workspaces).layout.has_scene());
    // Laid out on their cards, the matches are listed.
    assert!(!state.shown_layout().shows_matches_in_scene());

    for key in typed("edit") {
      state.key(key, &workspaces);
    }
    let shown = state.focus(0, &workspaces).layout;
    assert!(shown.has_scene() && shown.is_grid());
    assert!(shown.shows_matches_in_scene());
    assert_eq!(state.layout.layout.windows, OverviewWindows::Normal);

    state.key(Key::Escape, &workspaces);
    assert!(!state.focus(0, &workspaces).layout.has_scene());
  }

  #[test]
  fn arrows_bump_alike_both_ways_in_every_layout() {
    for layout in OverviewLayoutMode::all() {
      let workspaces = workspaces();
      let mut state = single(&workspaces, layout);
      // In the stack, across it first goes in among the windows.
      let (across, mode) = if layout.is_list() {
        state.key(Key::Left, &workspaces);
        (
          [(Key::Left, Toward::Left), (Key::Right, Toward::Right)],
          Mode::Windows,
        )
      } else {
        ([(Key::Up, Toward::Up), (Key::Up, Toward::Up)], Mode::Spaces)
      };

      for (key, toward) in across {
        state.key(key, &workspaces);
        assert_eq!(
          (state.selected(), state.mode),
          (1, mode),
          "{layout:?}"
        );
        assert_eq!(state.take_nudge(), Some(toward), "{layout:?}");
      }
    }
  }

  #[test]
  fn clicking_another_workspace_goes_to_it_in_every_layout() {
    let workspaces = workspaces();

    for layout in OverviewLayoutMode::all() {
      let mut state = single(&workspaces, layout);
      state.mouse_down(
        (0.0, 0.0),
        Hit {
          workspace: Some(0),
          window: None,
          control: None,
          point: None,
        },
      );
      assert_eq!(
        state.mouse_up(&workspaces),
        Some(focus_workspace("1")),
        "{layout:?}"
      );
      assert_eq!(state.selected(), 0, "{layout:?}");
    }
  }

  /// A window is a precise target, e.g. a search match outlined on a
  /// workspace not shown yet.
  #[test]
  fn clicking_a_window_of_another_workspace_goes_to_it() {
    let workspaces = workspaces();

    for layout in [
      OverviewLayoutMode::activities(),
      OverviewLayoutMode::stack(),
    ] {
      let mut state = single(&workspaces, layout);
      state.mouse_down(
        (0.0, 0.0),
        Hit {
          workspace: Some(0),
          window: Some(11),
          control: None,
          point: None,
        },
      );
      assert_eq!(
        state.mouse_up(&workspaces),
        Some(focus_window(11)),
        "{layout:?}"
      );
    }
  }

  #[test]
  fn only_a_window_picked_by_the_mouse_stays_where_it_is() {
    // On the workspace with two windows to step between.
    let mut workspaces = workspaces();
    workspaces[0].is_displayed = true;
    workspaces[1].is_displayed = false;
    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    let keeps = |state: &Interaction| {
      state.focus(0, &workspaces).keeps_window_in_view
    };

    state.key(Key::Space, &workspaces);
    assert_eq!(state.selected_window, Some(11));
    assert!(keeps(&state), "stepped to");

    let pointed = Hit {
      workspace: Some(0),
      window: Some(12),
      ..Hit::default()
    };
    state.mouse_move((10.0, 10.0), pointed, false);
    assert_eq!(state.selected_window, Some(12));
    assert!(!keeps(&state), "pointed at");

    state.key(Key::Left, &workspaces);
    assert!(keeps(&state), "stepped to again");
    state.pan();
    assert!(!keeps(&state), "panned away from");
  }

  #[test]
  fn pointing_at_a_shown_window_picks_it() {
    let workspaces = workspaces();
    let mut state = single(&workspaces, OverviewLayoutMode::stack());

    let changed = state.mouse_move(
      (10.0, 10.0),
      Hit {
        workspace: Some(1),
        window: Some(21),
        control: None,
        point: None,
      },
      false,
    );
    assert!(changed);
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.selected_window, Some(21));

    // Not in another workspace's miniature.
    state.mouse_move(
      (10.0, 10.0),
      Hit {
        workspace: Some(0),
        window: Some(11),
        control: None,
        point: None,
      },
      false,
    );
    assert_eq!(state.selected_window, Some(21));
  }

  /// A match pointed at elsewhere than the shown workspace, e.g. gathered
  /// into its room by the exposé's search, takes the list, but not the
  /// selection.
  #[test]
  fn pointing_at_a_match_anywhere_puts_the_list_on_it() {
    let mut state = interaction();
    press(&mut state, &typed("e"));
    let selected = (state.selected(), state.selected_window);

    for hwnd in [11, 12] {
      let hit = Hit {
        workspace: Some(0),
        window: Some(hwnd),
        ..Hit::default()
      };
      state.mouse_move((10.0, 10.0), hit, false);
      assert_eq!(state.current_match(), Some(hwnd));
    }
    assert_eq!(state.selected(), selected.0);
    assert_eq!(state.selected_window, selected.1);
  }

  #[test]
  fn space_on_an_empty_workspace_stays_put() {
    let mut state = interaction();

    press(&mut state, &[Key::End, Key::Space]);
    assert_eq!(state.mode, Mode::Spaces);
  }

  #[test]
  fn a_carried_window_drops_on_the_picked_workspace() {
    let mut state = interaction();

    press(&mut state, &[Key::Space, Key::Space]);
    assert_eq!(state.mode, Mode::Carrying);
    assert_eq!(state.floating(), Some(21));
    assert_eq!(state.drop_target(), Some(1));

    press(&mut state, &[Key::Left]);
    assert_eq!(state.drop_target(), Some(0));

    assert_eq!(
      press(&mut state, &[Key::Space]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "1".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(state.mode, Mode::Spaces);
    assert_eq!(state.carried, None);
  }

  #[test]
  fn dropping_where_it_came_from_moves_nothing() {
    let mut state = interaction();
    assert_eq!(
      press(&mut state, &[Key::Space, Key::Space, Key::Enter]),
      None
    );
  }

  #[test]
  fn backspace_steps_back_one_step() {
    let mut state = interaction();

    press(&mut state, &[Key::Space, Key::Space, Key::Backspace]);
    assert_eq!(state.mode, Mode::Windows);
    assert_eq!(state.carried, None);

    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.mode, Mode::Spaces);
    assert_eq!(state.selected_window, None);
  }

  #[test]
  fn escape_cancels_and_delete_closes_the_picked_window() {
    let mut state = interaction();
    assert_eq!(
      press(&mut state, &[Key::Escape]),
      Some(OverviewAction::Cancel)
    );

    assert_eq!(press(&mut state, &[Key::Delete]), None, "nothing picked");
    assert_eq!(
      press(&mut state, &[Key::Space, Key::Delete]),
      Some(OverviewAction::CloseWindow(21))
    );
  }

  #[test]
  fn the_wm_workspace_keybindings_do_as_the_overview_keys() {
    let workspaces = workspaces();
    let named = |name: &str| name.to_string();

    let mut state = interaction();
    press(&mut state, &[Key::Left, Key::Down, Key::Right]);
    assert_eq!(
      (state.mode, state.selected_window),
      (Mode::Windows, Some(12))
    );

    // `move --workspace` sends what is picked, `close` closes it, and
    // `focus --workspace` goes there.
    assert_eq!(
      state
        .input(&OverviewInput::MoveToWorkspace(named("3")), &workspaces),
      Some(OverviewAction::MoveWindow {
        hwnd: 12,
        workspace: named("3"),
        monitor: MONITOR,
      })
    );
    assert_eq!(
      state.input(&OverviewInput::CloseWindow, &workspaces),
      Some(OverviewAction::CloseWindow(11))
    );
    assert_eq!(
      state.input(&OverviewInput::FocusWorkspace(named("3")), &workspaces),
      Some(focus_workspace("3"))
    );

    // The next and previous workspace are stepped to, not switched to.
    let mut state = interaction();
    assert_eq!(
      state.input(&OverviewInput::NextWorkspace, &workspaces),
      None
    );
    assert_eq!(state.selected(), 2);
    state.input(&OverviewInput::PreviousWorkspace, &workspaces);
    assert_eq!(state.selected(), 1);
  }

  #[test]
  fn the_wm_keybindings_act_on_what_is_picked() {
    let mut workspaces = workspaces();
    workspaces.push(OverviewWorkspace {
      is_new: true,
      ..card("4")
    });
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    assert_eq!(
      state.pick(&workspaces),
      Some(OverviewPick::Workspace {
        name: "2".to_string(),
        monitor: MONITOR,
      }),
      "the browsed workspace"
    );

    state.key(Key::Space, &workspaces);
    assert_eq!(
      state.pick(&workspaces),
      Some(OverviewPick::Window {
        hwnd: 21,
        monitor: MONITOR,
      })
    );

    state.key(Key::Space, &workspaces);
    assert_eq!(state.pick(&workspaces), None, "carrying it");

    let mut state = single(&workspaces, OverviewLayoutMode::activities());
    state.key(Key::End, &workspaces);
    assert_eq!(
      state.pick(&workspaces),
      None,
      "a workspace yet to be made"
    );
  }

  #[test]
  fn the_selection_follows_the_wm_focus() {
    let workspaces = workspaces();
    let mut state = interaction();
    let focus = |window: Option<isize>, workspace: &str| WmFocus {
      window,
      workspace: Some(workspace.to_string()),
      monitor: Some(MONITOR),
    };
    let at = |state: &Interaction| {
      (state.selected(), state.mode, state.selected_window)
    };

    // E.g. `focus --direction` went on to another workspace's window.
    state.wm_focus = focus(Some(12), "1");
    assert_eq!(
      state.input(&OverviewInput::FollowFocus, &workspaces),
      None
    );
    assert_eq!(at(&state), (0, Mode::Windows, Some(12)));

    // On an empty workspace, it browses that.
    state.wm_focus = focus(None, "3");
    state.input(&OverviewInput::FollowFocus, &workspaces);
    assert_eq!(at(&state), (2, Mode::Spaces, None));

    // A carried window stays carried.
    press(&mut state, &[Key::Left, Key::Space, Key::Space]);
    state.wm_focus = focus(Some(12), "1");
    state.input(&OverviewInput::FollowFocus, &workspaces);
    assert_eq!(at(&state), (1, Mode::Carrying, Some(21)));
  }

  #[test]
  fn closing_without_a_pick_goes_back_to_where_the_focus_was() {
    let mut workspaces = workspaces();
    let start = WmFocus {
      window: Some(21),
      workspace: Some("2".to_string()),
      monitor: Some(MONITOR),
    };
    let mut state = interaction();
    state.opened_on(start.clone());

    assert_eq!(
      state.key(Key::Escape, &workspaces),
      Some(OverviewAction::Cancel),
      "the focus never moved"
    );

    // A keybinding of the WM's moved it.
    state.wm_focus = WmFocus {
      window: Some(12),
      workspace: Some("1".to_string()),
      ..start
    };
    assert_eq!(
      state.key(Key::Escape, &workspaces),
      Some(focus_window(21))
    );

    // Moved off its workspace meanwhile, the window isn't followed.
    let moved = workspaces[1].windows.remove(0);
    workspaces[2].windows.push(moved);
    assert_eq!(
      state.key(Key::Escape, &workspaces),
      Some(focus_workspace("2"))
    );
  }

  #[test]
  fn the_wm_keybindings_reach_the_special_workspace() {
    let workspaces = with_special();
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    assert_eq!(
      state.input(&OverviewInput::MoveToSpecialWorkspace, &workspaces),
      None,
      "no window to send while browsing"
    );
    assert_eq!(
      state.input(&OverviewInput::FocusSpecialWorkspace, &workspaces),
      Some(focus_workspace("special"))
    );
  }

  /// Exact matches rank by where they start, before any by letters in
  /// order, which rank by how tight they are.
  #[test]
  fn search_matches_exactly_then_by_letters_in_order() {
    let code = "visual studio code";
    assert_eq!(text_score(code, "studio"), Some(7));
    assert_eq!(text_score(code, "vsc"), Some(LOOSE_MATCH + 14));
    assert_eq!(text_score(code, "vsd"), Some(LOOSE_MATCH + 10));
    assert!(text_score(code, "vsd") < text_score(code, "vsc"));
    assert!(text_score(code, "code") < text_score(code, "vsc"));
    assert_eq!(text_score(code, "csv"), None, "not in order");
    assert_eq!(text_score(code, "vsx"), None);
    assert_eq!(text_score("terminal", "t"), Some(0));
  }

  #[test]
  fn letters_in_order_only_match_without_an_exact_match() {
    let at = |hwnd, title: &str| {
      window(hwnd, title, Rect::from_xy(0, 0, 960, 540))
    };
    let workspaces = vec![OverviewWorkspace {
      is_displayed: true,
      windows: vec![
        at(1, "Team chat"),
        at(2, "Timesheet calendar"),
        at(3, "Visual Studio Code"),
      ],
      ..card("1")
    }];
    let found = |query: &str| {
      find_matches(query, &workspaces)
        .iter()
        .map(|found| found.hwnd)
        .collect::<Vec<_>>()
    };

    assert_eq!(
      found("tea"),
      [1],
      "the loose \"timesheet calendar\" drops"
    );
    assert_eq!(found("vsc"), [3], "loose, with nothing exact");

    // What the screens show matches what the search counts.
    let mut state = single(&workspaces, OverviewLayoutMode::expose());
    press_on(&mut state, &workspaces, &typed("tea"));
    let focus = state.focus(0, &workspaces);
    let shown = workspaces[0]
      .windows
      .iter()
      .filter(|window| focus.is_match(window))
      .count();
    assert_eq!(shown, focus.search.hits);
  }

  #[test]
  fn typing_puts_the_list_on_the_best_match_and_leaves_the_view() {
    let mut state = interaction();
    let view = |state: &Interaction| {
      (state.selected(), state.mode, state.selected_window)
    };
    let before = view(&state);
    assert!(!state.is_searching());

    // The first character already searches.
    press(&mut state, &[Key::Text('t')]);
    assert!(state.is_searching());
    assert_eq!(state.query, "t");
    assert_eq!(state.current_match(), Some(11), "Terminal, at its start");
    assert_eq!(view(&state), before, "the view stays put");

    // "Editor" has it later than "Terminal", which a longer query drops.
    press(&mut state, &typed("o"));
    assert_eq!(state.query, "to");
    assert_eq!(state.current_match(), Some(12));
    assert_eq!(view(&state), before);

    // Taking a character back puts the list on the best match again.
    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.query, "t");
    assert_eq!(state.current_match(), Some(11));
    assert_eq!(view(&state), before);
  }

  #[test]
  fn every_typed_character_is_searched_for() {
    // What used to be commands, and the digits.
    for text in ['/', '?', 'x', 's', 'n', 'N', 'h', 'j', 'k', 'l', '1'] {
      let mut state = interaction();
      assert_eq!(press(&mut state, &[Key::Text(text)]), None);
      assert_eq!(state.query, text.to_string());
      assert!(!state.shows_shortcuts);
      assert_eq!(state.layout, OverviewLayoutMode::activities());
    }
  }

  #[test]
  fn a_space_is_typed_only_into_a_query() {
    let mut state = interaction();

    press(&mut state, &[Key::Space]);
    assert_eq!(state.query, "");
    assert_eq!(state.mode, Mode::Windows, "looks inside");

    press(&mut state, &typed("my file"));
    assert_eq!(state.query, "my file");
    assert_eq!(state.carried, None, "lifts nothing");
  }

  #[test]
  fn a_query_without_a_match_leaves_the_cursor_where_it_is() {
    let mut state = interaction();

    press(&mut state, &typed("zzz"));
    assert_eq!((state.selected(), state.mode), (1, Mode::Spaces));
    assert_eq!(press(&mut state, &[Key::Enter]), None);
    assert_eq!(press(&mut state, &[Key::Down, Key::Tab]), None);
    assert_eq!((state.selected(), state.mode), (1, Mode::Spaces));
    assert_eq!(state.query, "zzz", "still typing");
  }

  #[test]
  fn enter_in_a_search_goes_to_the_picked_match() {
    let mut state = interaction();

    press(&mut state, &typed("term"));
    assert_eq!(press(&mut state, &[Key::Enter]), Some(focus_window(11)));

    let mut state = interaction();
    press(&mut state, &typed(".exe"));
    assert_eq!(
      press(&mut state, &[Key::Tab, Key::Enter]),
      Some(focus_window(21)),
      "the one stepped to"
    );
  }

  #[test]
  fn matches_are_stepped_through_while_typing_goes_on() {
    let workspaces = workspaces();
    let mut state = interaction();
    let at = |state: &Interaction| {
      (
        state.selected_window,
        state.search_field(&workspaces).current,
      )
    };

    // Editor has it at its start, then Terminal, then Browser. Typing
    // picks no window; stepping does.
    press(&mut state, &typed("e"));
    assert_eq!(state.search_field(&workspaces).hits, 3);
    assert_eq!(at(&state), (None, Some(0)), "the list on Editor");

    for (keys, expected) in [
      ([Key::Tab], (Some(11), Some(1))),
      ([Key::Down], (Some(21), Some(2))),
      ([Key::Right], (Some(12), Some(0))),
      ([Key::Up], (Some(21), Some(2))),
      ([Key::BackTab], (Some(11), Some(1))),
      ([Key::Left], (Some(12), Some(0))),
      ([Key::Up], (Some(21), Some(2))),
      ([Key::Home], (Some(12), Some(0))),
      ([Key::End], (Some(21), Some(2))),
    ] {
      press(&mut state, &keys);
      assert_eq!(at(&state), expected, "{keys:?}");
      assert_eq!(state.query, "e", "the search stays on");
    }

    // Typing on narrows it down, the list back on the best, leaving the
    // pick where it was.
    press(&mut state, &typed("d"));
    assert_eq!(state.query, "ed");
    assert_eq!(at(&state), (Some(21), Some(0)));
  }

  #[test]
  fn escape_clears_a_query_before_it_closes() {
    let mut state = interaction();

    assert_eq!(press(&mut state, &typed("term")), None);
    assert_eq!(press(&mut state, &[Key::Tab, Key::Escape]), None);
    assert_eq!(state.query, "");
    assert_eq!(state.selected_window, Some(11), "the match stepped to");

    assert_eq!(
      press(&mut state, &[Key::Escape]),
      Some(OverviewAction::Cancel)
    );
  }

  #[test]
  fn backspace_empties_a_query_before_it_steps_back() {
    let mut state = interaction();

    press(&mut state, &typed("te"));
    press(&mut state, &[Key::Down, Key::Backspace, Key::Backspace]);
    assert_eq!(state.query, "");
    assert_eq!(state.mode, Mode::Windows, "the match stepped to stays");

    // With none left, it steps back as ever, and the arrows move again.
    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.mode, Mode::Spaces);
    press(&mut state, &[Key::Right]);
    assert_eq!(state.selected(), 1);
  }

  #[test]
  fn a_search_while_carrying_aims_the_drop() {
    let mut state = interaction();

    press(&mut state, &[Key::Space, Key::Space]);
    press(&mut state, &typed("e"));
    assert_eq!((state.selected(), state.mode), (1, Mode::Carrying));
    press(&mut state, &[Key::End]);
    assert_eq!(state.selected(), 1, "its last match");
    assert_eq!(state.carried, Some(21));

    press(&mut state, &[Key::Home]);
    assert_eq!(
      press(&mut state, &[Key::Enter]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "1".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(state.query, "", "dropping ends the search");
  }

  #[test]
  fn clicks_go_to_windows_and_workspaces_or_cancel() {
    let workspaces = workspaces();
    let mut state = interaction();

    let window = Hit {
      workspace: Some(0),
      window: Some(11),
      control: None,
      point: None,
    };
    state.mouse_down((10.0, 10.0), window);
    assert_eq!(state.mouse_up(&workspaces), Some(focus_window(11)));

    let card = Hit {
      workspace: Some(2),
      window: None,
      control: None,
      point: None,
    };
    state.mouse_down((10.0, 10.0), card);
    assert_eq!(state.mouse_up(&workspaces), Some(focus_workspace("3")));

    state.mouse_down((10.0, 10.0), Hit::default());
    assert_eq!(state.mouse_up(&workspaces), Some(OverviewAction::Cancel));
  }

  #[test]
  fn arrows_and_the_wheel_nudge_where_they_cant_go() {
    let workspaces = workspaces();
    let mut state = interaction();

    press(&mut state, &[Key::Right]);
    assert_eq!(state.take_nudge(), None);
    press(&mut state, &[Key::Right]);
    assert_eq!(state.selected(), 2);
    assert_eq!(state.take_nudge(), Some(Toward::Right));
    assert_eq!(state.take_nudge(), None, "bumps once");

    state.wheel(false, &workspaces);
    state.wheel(false, &workspaces);
    assert_eq!(state.take_nudge(), None);
    state.wheel(false, &workspaces);
    assert_eq!(state.selected(), 0);
    assert_eq!(state.take_nudge(), Some(Toward::Left));
  }

  #[test]
  fn a_held_card_shows_pressed_until_let_go_or_dragged_from() {
    let workspaces = workspaces();
    let mut state = interaction();
    let grab = Hit {
      workspace: Some(1),
      window: Some(21),
      control: None,
      point: None,
    };
    let pressed =
      |state: &Interaction| state.focus(0, &workspaces).pressed;

    state.mouse_down((100.0, 100.0), grab);
    assert_eq!(pressed(&state), Some(1));
    state.mouse_up(&workspaces);
    assert_eq!(pressed(&state), None);

    state.mouse_down((100.0, 100.0), grab);
    state.mouse_move((400.0, 100.0), grab, true);
    assert_eq!(pressed(&state), None, "dragged from");

    let search = Hit {
      control: Some(Control::Search),
      ..Hit::default()
    };
    state.mouse_up(&workspaces);
    state.mouse_down((10.0, 10.0), search);
    assert_eq!(pressed(&state), None, "not a card");
  }

  #[test]
  fn dragging_a_window_onto_another_card_moves_it() {
    let workspaces = workspaces();
    let mut state = interaction();
    let grab = Hit {
      workspace: Some(1),
      window: Some(21),
      control: None,
      point: None,
    };

    state.mouse_down((100.0, 100.0), grab);
    state.mouse_move((102.0, 101.0), grab, true);
    assert_eq!(state.drag, None, "a little slop stays a click");

    let over = Hit {
      workspace: Some(2),
      window: None,
      control: None,
      point: None,
    };
    assert!(state.mouse_move((400.0, 100.0), over, true));
    assert_eq!(state.floating(), Some(21));
    assert_eq!(state.drop_target(), Some(2));

    assert_eq!(
      state.mouse_up(&workspaces),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "3".to_string(),
        monitor: MONITOR,
      })
    );
    assert_eq!(state.drag, None);
  }

  #[test]
  fn dropping_a_drag_over_a_window_places_it_beside_that_window() {
    let workspaces = workspaces();
    let mut state = interaction();
    let grab = Hit {
      workspace: Some(1),
      window: Some(21),
      ..Hit::default()
    };
    let over = |point| Hit {
      workspace: Some(0),
      window: Some(12),
      point: Some(point),
      ..Hit::default()
    };

    state.mouse_down((100.0, 100.0), grab);
    state.mouse_move((400.0, 100.0), over((1800, 500)), true);
    assert_eq!(
      state.focus(0, &workspaces).drop_beside,
      Some((12, Toward::Right))
    );
    state.mouse_move((400.0, 100.0), over((1500, 50)), true);
    assert_eq!(
      state.focus(0, &workspaces).drop_beside,
      Some((12, Toward::Up))
    );

    assert_eq!(
      state.mouse_up(&workspaces),
      Some(OverviewAction::PlaceWindow {
        hwnd: 21,
        workspace: "1".to_string(),
        monitor: MONITOR,
        point: Point { x: 1500, y: 50 },
      })
    );
  }

  #[test]
  fn a_window_dragged_within_its_workspace_is_placed_but_not_onto_itself()
  {
    let workspaces = workspaces();
    let mut state = interaction();
    let grab = Hit {
      workspace: Some(0),
      window: Some(12),
      ..Hit::default()
    };
    let drop_at = |state: &mut Interaction, point| {
      state.mouse_down((100.0, 100.0), grab);
      state.mouse_move(
        (400.0, 100.0),
        Hit {
          point: Some(point),
          ..grab
        },
        true,
      );
      state.mouse_up(&workspaces)
    };

    assert_eq!(
      drop_at(&mut state, (100, 500)),
      Some(OverviewAction::PlaceWindow {
        hwnd: 12,
        workspace: "1".to_string(),
        monitor: MONITOR,
        point: Point { x: 100, y: 500 },
      })
    );
    assert_eq!(drop_at(&mut state, (1500, 500)), None, "onto itself");
  }

  #[test]
  fn dropping_a_drag_on_its_own_card_moves_nothing() {
    let workspaces = workspaces();
    let mut state = interaction();
    let grab = Hit {
      workspace: Some(1),
      window: Some(21),
      control: None,
      point: None,
    };

    state.mouse_down((100.0, 100.0), grab);
    state.mouse_move((300.0, 100.0), grab, true);
    assert_eq!(state.mouse_up(&workspaces), None);
  }

  #[test]
  fn middle_click_closes_a_window() {
    let state = interaction();
    let hit = Hit {
      workspace: Some(0),
      window: Some(12),
      control: None,
      point: None,
    };

    assert_eq!(
      state.middle_click(hit),
      Some(OverviewAction::CloseWindow(12))
    );
    assert_eq!(state.middle_click(Hit::default()), None);
  }

  #[test]
  fn sync_finds_the_matches_among_the_windows_there_now() {
    let old = workspaces();
    let mut state = interaction();
    press(&mut state, &typed("e"));
    assert_eq!(state.search_field(&old).hits, 3);

    // Workspace 1 goes away, along with two of them.
    let new = old[1..].to_vec();
    state.sync(&old, &[screen(MONITOR, new.clone())]);
    assert_eq!(state.search_field(&new).hits, 1);
    assert_eq!(
      state.current_match(),
      Some(21),
      "the list on what is left"
    );
    assert_eq!(press(&mut state, &[Key::Tab]), None);
    assert_eq!((state.selected(), state.selected_window), (0, Some(21)));
  }

  #[test]
  fn sync_keeps_the_selection_by_name() {
    let old = workspaces();
    let mut state = interaction();

    // Carry a window from workspace 1 over to workspace 2, then have
    // workspace 1 go away along with the window.
    press(&mut state, &[Key::Left, Key::Space, Key::Space, Key::Right]);
    let new = old[1..].to_vec();
    state.sync(&old, &[screen(MONITOR, new)]);

    assert_eq!(state.selected(), 0, "still on workspace 2");
    assert_eq!(state.carried, None);
    assert_eq!(state.mode, Mode::Spaces);
  }

  /// `workspaces` with the special workspace, empty, after them.
  fn with_special() -> Vec<OverviewWorkspace> {
    let mut workspaces = workspaces();
    workspaces.push(OverviewWorkspace {
      is_special: true,
      ..card("special")
    });
    workspaces
  }

  #[test]
  fn the_special_workspace_comes_last() {
    let workspaces = with_special();
    let special = workspaces.len() - 1;

    for (layout, back, forward) in [
      (OverviewLayoutMode::activities(), Key::Left, Key::Right),
      (OverviewLayoutMode::stack(), Key::Up, Key::Down),
    ] {
      let mut state = single(&workspaces, layout);
      let mut press = |keys: &[Key]| {
        for key in keys {
          state.key(*key, &workspaces);
        }
        state.selected()
      };

      assert_eq!(press(&[forward, forward]), special);
      assert_eq!(press(&[forward]), special, "the last one");
      assert_eq!(press(&[back]), special - 1);
      assert_eq!(press(&[Key::Home, Key::End]), special);
    }
  }

  #[test]
  fn minus_goes_to_the_special_workspace_like_a_digit() {
    let workspaces = with_special();
    let mut state = single(&workspaces, OverviewLayoutMode::activities());
    let press = |state: &mut Interaction, keys: &[Key]| {
      keys
        .iter()
        .fold(None, |_, key| state.key(*key, &workspaces))
    };

    assert_eq!(
      press(&mut state, &[Key::Alt('-')]),
      Some(focus_workspace("special"))
    );
    assert_eq!(
      press(&mut state, &[Key::Space, Key::AltShift('-')]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "special".to_string(),
        monitor: MONITOR,
      }),
      "sends the picked window"
    );

    let mut state = single(&workspaces, OverviewLayoutMode::activities());
    assert_eq!(
      press(&mut state, &[Key::Space, Key::Space, Key::Alt('-')]),
      Some(OverviewAction::MoveWindow {
        hwnd: 21,
        workspace: "special".to_string(),
        monitor: MONITOR,
      }),
      "drops the carried window"
    );
    assert_eq!(state.mode, Mode::Spaces);

    // During a search too, as it types nothing.
    press(&mut state, &typed("zzz"));
    assert_eq!(
      press(&mut state, &[Key::Alt('-')]),
      Some(focus_workspace("special"))
    );
  }

  #[test]
  fn minus_does_nothing_without_a_special_card() {
    let mut state = interaction();
    assert_eq!(press(&mut state, &[Key::Alt('-')]), None);
  }

  #[test]
  fn digits_by_position_skip_the_special_workspace() {
    let mut workspaces = with_special();
    for (workspace, name) in
      workspaces.iter_mut().zip(["web", "code", "chat"])
    {
      workspace.name = name.to_string();
    }
    workspaces.swap(0, 3);
    let mut state = single(&workspaces, OverviewLayoutMode::activities());

    assert_eq!(
      state.key(Key::Alt('1'), &workspaces),
      Some(focus_workspace("code"))
    );
    assert_eq!(state.key(Key::Alt('4'), &workspaces), None);
  }

  /// Working area of the first screen of `two_screens`.
  const FIRST: (i32, i32, i32, i32) = (0, 0, 1920, 1040);

  /// `two_screens_at`, side by side.
  fn two_screens() -> Vec<OverviewScreen> {
    two_screens_at(Rect::from_xy(1920, 0, 1920, 1040))
  }

  /// A screen of monitor 1, focused, showing "1" (with "Terminal") and
  /// "2" (with "Editor"), and one of monitor 2 at `second` showing "3"
  /// (with "Browser") and "4"; each with the special workspace's card,
  /// last.
  fn two_screens_at(second: Rect) -> Vec<OverviewScreen> {
    let special = || OverviewWorkspace {
      is_special: true,
      ..card("special")
    };
    let full = Rect::from_xy(0, 0, 1920, 1000);
    let (x, y, width, height) = FIRST;

    vec![
      OverviewScreen {
        is_focused: true,
        rect: Rect::from_xy(x, y, width, height),
        ..screen(
          1,
          vec![
            OverviewWorkspace {
              is_displayed: true,
              windows: vec![window(11, "Terminal", full.clone())],
              ..card("1")
            },
            OverviewWorkspace {
              windows: vec![window(12, "Editor", full.clone())],
              ..card("2")
            },
            special(),
          ],
        )
      },
      OverviewScreen {
        rect: second,
        ..screen(
          2,
          vec![
            OverviewWorkspace {
              is_displayed: true,
              windows: vec![window(31, "Browser", full)],
              ..card("3")
            },
            card("4"),
            special(),
          ],
        )
      },
    ]
  }

  fn press_on(
    state: &mut Interaction,
    workspaces: &[OverviewWorkspace],
    keys: &[Key],
  ) -> Option<OverviewAction> {
    keys.iter().fold(None, |_, key| state.key(*key, workspaces))
  }

  #[test]
  fn each_screen_starts_on_its_displayed_workspace() {
    let state = Interaction::new(
      &two_screens(),
      OverviewLayoutMode::activities(),
      6.0,
    );

    assert_eq!(state.active, 0, "the focused screen has the keyboard");
    assert_eq!(state.selected(), 0);
    assert_eq!(state.screens[1].cards, 3..6);
    assert_eq!(state.screens[1].shown, 3);
  }

  #[test]
  fn arrows_go_on_to_the_next_screen_past_the_end_of_the_row() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &[Key::Right, Key::Right]);
    assert_eq!((state.active, state.selected()), (0, 2), "its special");
    press_on(&mut state, &workspaces, &[Key::Right]);
    assert_eq!((state.active, state.selected()), (1, 3), "past its end");
    assert_eq!(state.screens[0].shown, 2, "the left one stays put");

    press_on(
      &mut state,
      &workspaces,
      &[Key::Right, Key::Right, Key::Right],
    );
    assert_eq!(state.selected(), 5, "nothing further right");

    press_on(&mut state, &workspaces, &[Key::Home, Key::Left]);
    assert_eq!((state.active, state.selected()), (0, 2));

    press_on(&mut state, &workspaces, &[Key::Home, Key::End]);
    assert_eq!(state.selected(), 2, "the end of its own row");
  }

  #[test]
  fn arrows_only_cross_toward_a_screen_that_way() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &[Key::Left, Key::Up]);
    assert_eq!((state.active, state.selected()), (0, 0));

    press_on(&mut state, &workspaces, &[Key::Down, Key::Down]);
    assert_eq!((state.active, state.selected()), (0, 0), "none below");
  }

  #[test]
  fn screens_out_of_line_are_not_crossed_to() {
    let screens = two_screens_at(Rect::from_xy(1920, 1040, 1920, 1040));
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &[Key::End, Key::Right]);
    assert_eq!((state.active, state.selected()), (0, 2));
  }

  #[test]
  fn stacked_screens_are_crossed_up_and_down() {
    let screens = two_screens_at(Rect::from_xy(0, 1040, 1920, 1040));
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &[Key::End, Key::Right]);
    assert_eq!((state.active, state.selected()), (0, 2), "nothing right");

    // Down into the windows, then off their bottom edge onto the screen
    // below, onto what that screen shows.
    press_on(&mut state, &workspaces, &[Key::Home, Key::Down]);
    assert_eq!(state.mode, Mode::Windows);
    press_on(&mut state, &workspaces, &[Key::Down]);
    assert_eq!((state.active, state.selected()), (1, 3));
    assert_eq!(state.mode, Mode::Spaces);

    press_on(&mut state, &workspaces, &[Key::Up]);
    assert_eq!((state.active, state.selected()), (0, 0));
  }

  #[test]
  fn the_stack_crosses_sideways_onto_the_shown_workspace() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::stack(), 6.0);

    // Sideways goes in among the windows, then off their edge onto the
    // next screen.
    press_on(&mut state, &workspaces, &[Key::Down, Key::Up, Key::Right]);
    assert_eq!((state.active, state.mode), (0, Mode::Windows));
    press_on(&mut state, &workspaces, &[Key::Right]);
    assert_eq!((state.active, state.selected()), (1, 3));
    assert_eq!(state.mode, Mode::Spaces);

    press_on(&mut state, &workspaces, &[Key::Down, Key::Left]);
    assert_eq!((state.active, state.selected()), (0, 0), "its shown one");

    press_on(&mut state, &workspaces, &[Key::Space, Key::Right]);
    assert_eq!((state.active, state.selected()), (1, 4));
    assert_eq!(state.mode, Mode::Spaces);

    press_on(&mut state, &workspaces, &[Key::Right]);
    assert_eq!((state.active, state.selected()), (1, 4), "none further");
    assert_eq!(state.take_nudge(), Some(Toward::Right));
  }

  #[test]
  fn stacked_screens_are_crossed_past_the_ends_of_the_stack() {
    let screens = two_screens_at(Rect::from_xy(0, 1040, 1920, 1040));
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::stack(), 6.0);

    // Off the windows of the last workspace with any, down its stack and
    // past its end onto the start of the one below.
    press_on(&mut state, &workspaces, &[Key::Down, Key::Space, Key::Down]);
    assert_eq!((state.active, state.selected()), (0, 2));
    press_on(&mut state, &workspaces, &[Key::Down]);
    assert_eq!((state.active, state.selected()), (1, 3));

    press_on(&mut state, &workspaces, &[Key::Space, Key::Up]);
    assert_eq!((state.active, state.selected()), (0, 2), "its last");
  }

  #[test]
  fn only_the_screen_with_the_keyboard_marks_it() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    assert!(state.focus(0, &workspaces).marks_keyboard);
    assert!(!state.focus(1, &workspaces).marks_keyboard);

    state.activate(1);
    assert!(!state.focus(0, &workspaces).marks_keyboard);
    assert!(state.focus(1, &workspaces).marks_keyboard);

    let alone = single(&workspaces[..3], OverviewLayoutMode::activities());
    assert!(!alone.focus(0, &workspaces).marks_keyboard, "one screen");
  }

  #[test]
  fn the_wheel_stays_on_its_screen() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    for _ in 0..4 {
      state.wheel(true, &workspaces);
    }
    assert_eq!((state.active, state.selected()), (0, 2));
  }

  #[test]
  fn a_carried_window_crosses_to_the_other_screen() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    assert_eq!(
      press_on(
        &mut state,
        &workspaces,
        &[
          Key::Space,
          Key::Space,
          Key::Right,
          Key::Right,
          Key::Right,
          Key::Space,
        ],
      ),
      Some(OverviewAction::MoveWindow {
        hwnd: 11,
        workspace: "3".to_string(),
        monitor: 2,
      })
    );
  }

  #[test]
  fn search_finds_windows_on_every_screen_and_follows_them() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &typed("brow"));

    assert_eq!(
      state.focus(1, &workspaces).search.hits,
      1,
      "on every screen"
    );

    // Typing alone leaves the view where it is; going to the match takes
    // it there.
    assert_eq!((state.active, state.selected_window), (0, None));
    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Enter]),
      Some(OverviewAction::FocusWindow {
        hwnd: 31,
        monitor: 2,
      })
    );
  }

  #[test]
  fn special_windows_count_once_in_a_search() {
    let mut screens = two_screens();
    for screen in &mut screens {
      let special = screen.workspaces.last_mut().expect("special");
      special.windows =
        vec![window(51, "Notes", Rect::from_xy(0, 0, 1920, 1000))];
    }
    screens[1].workspaces[0].is_displayed = false;
    screens[1].workspaces[2].is_displayed = true;
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);
    press_on(&mut state, &workspaces, &typed("notes"));
    assert_eq!(state.search_field(&workspaces).hits, 1);

    press_on(&mut state, &workspaces, &[Key::Tab]);
    assert_eq!(
      (state.active, state.selected(), state.selected_window),
      (1, 5, Some(51)),
      "on the screen showing it"
    );
  }

  #[test]
  fn the_search_field_lists_the_matches() {
    let workspaces = workspaces();
    let mut state = interaction();
    let field = |state: &Interaction| state.search_field(&workspaces);
    let listed = |state: &Interaction| {
      field(state)
        .results
        .iter()
        .map(|result| (result.hwnd, result.workspace.clone()))
        .collect::<Vec<_>>()
    };
    assert_eq!(field(&state), SearchField::default());

    press(&mut state, &[Key::Text('e')]);
    let typing_e = field(&state);
    assert_eq!(
      (typing_e.query.as_str(), typing_e.hits, typing_e.current),
      ("e", 3, Some(0))
    );
    assert_eq!(
      listed(&state),
      [
        (12, "1".to_string()),
        (11, "1".to_string()),
        (21, "2".to_string())
      ]
    );
    assert_eq!(typing_e.results[0].title, "Editor");
    assert_eq!(typing_e.results[0].process_name, "Editor.exe");

    // Which match the list is on shows as they are stepped through.
    press(&mut state, &[Key::Down]);
    assert_eq!(field(&state).current, Some(1));

    // Pointing at a match, or at its row, puts the list on it.
    let editor = Hit {
      workspace: Some(0),
      window: Some(12),
      ..Hit::default()
    };
    state.mouse_move((10.0, 10.0), editor, false);
    assert_eq!(field(&state).current, Some(0));
    let browser_row = Hit {
      control: Some(Control::Result(21)),
      ..Hit::default()
    };
    state.mouse_move((10.0, 10.0), browser_row, false);
    assert_eq!(field(&state).current, Some(2));

    press(&mut state, &[Key::Escape]);
    assert_eq!(field(&state), SearchField::default());
  }

  #[test]
  fn the_expose_searches_without_a_list() {
    let workspaces = workspaces();
    let mut state = single(&workspaces, OverviewLayoutMode::expose());
    press_on(&mut state, &workspaces, &[Key::Text('e')]);

    let field = state.search_field(&workspaces);
    assert!(!field.lists);
    assert!(field.results.is_empty());
    assert_eq!((field.hits, field.current), (3, Some(0)), "still counted");
  }

  /// Laid-out windows leave the matches to the list only while a search
  /// dims the rest in place: spread or shelved, they show themselves.
  #[test]
  fn laid_out_windows_list_matches_only_while_dimming() {
    let workspaces = workspaces();
    let lists = |search_style| {
      let mut layout = OverviewLayoutMode::activities();
      layout.layout.search_style = search_style;
      let mut state = single(&workspaces, layout);
      press_on(&mut state, &workspaces, &[Key::Text('e')]);
      state.search_field(&workspaces).lists
    };
    assert!(lists(OverviewExposeSearch::Dim));
    assert!(!lists(OverviewExposeSearch::Spread));
    assert!(!lists(OverviewExposeSearch::Shelf));

    let mut state = single(&workspaces, OverviewLayoutMode::stack());
    press_on(&mut state, &workspaces, &[Key::Text('e')]);
    assert!(state.search_field(&workspaces).lists, "cards list them");
  }

  #[test]
  fn ctrl_backspace_clears_the_query_and_stays_open() {
    let mut state = interaction();
    press(&mut state, &typed("edit"));
    assert!(state.is_searching());

    assert_eq!(press(&mut state, &[Key::CtrlBackspace]), None);
    assert!(!state.is_searching());
    assert_eq!(state.query, "");

    // Without a query, it neither steps back nor closes.
    let mode = state.mode;
    assert_eq!(press(&mut state, &[Key::CtrlBackspace]), None);
    assert_eq!(state.mode, mode);
  }

  #[test]
  fn the_list_scrolls_to_keep_its_match_in_view() {
    let titles = (0..10)
      .map(|index| {
        window(100 + index, "Doc", Rect::from_xy(0, 0, 1920, 1000))
      })
      .collect::<Vec<_>>();
    let workspaces = vec![OverviewWorkspace {
      is_displayed: true,
      windows: titles,
      ..card("1")
    }];
    let mut state = single(&workspaces, OverviewLayoutMode::activities());
    press_on(&mut state, &workspaces, &typed("doc"));

    let field = state.search_field(&workspaces);
    assert_eq!((field.hits, field.first), (10, 0));
    assert_eq!(field.results.len(), MAX_RESULTS);

    press_on(&mut state, &workspaces, &[Key::End]);
    let field = state.search_field(&workspaces);
    assert_eq!(field.current, Some(9));
    assert_eq!(field.first, 10 - MAX_RESULTS);
    assert_eq!(field.results.len(), MAX_RESULTS);
  }

  /// A settings panel listing settings `ids`, as the WM fills it.
  fn panel(ids: &[u32]) -> Arc<OverviewSettings> {
    let row = |id: u32| OverviewSettingRow {
      id: OverviewSettingId(id),
      label: format!("setting_{id}"),
      value: "on".to_string(),
      swatch: None,
      is_changed: false,
      help: String::new(),
      inert: None,
    };
    Arc::new(OverviewSettings {
      layout: 0,
      groups: vec![OverviewSettingGroup {
        title: "Layout".to_string(),
        rows: ids.iter().copied().map(row).collect(),
      }],
      unsaved: 0,
      note: None,
    })
  }

  fn settings(action: OverviewSettingsAction) -> OverviewAction {
    OverviewAction::Settings(action)
  }

  fn step(id: u32, steps: i32) -> OverviewAction {
    settings(OverviewSettingsAction::Step {
      id: OverviewSettingId(id),
      steps,
    })
  }

  /// The settings panel's selected row, as the screen shows it.
  fn selected_setting(state: &Interaction) -> Option<usize> {
    state
      .focus(0, &workspaces())
      .settings
      .map(|focus| focus.selected)
  }

  #[test]
  fn f2_opens_the_settings_panel_which_takes_the_keys() {
    let mut state = interaction();
    assert_eq!(state.settings_layout(), None);

    press(&mut state, &[Key::F2]);
    assert_eq!(state.settings_layout(), Some(0));
    // It shows once the WM fills it.
    assert_eq!(selected_setting(&state), None);
    state.sync_settings(Some(panel(&[1, 2, 3])));
    assert_eq!(selected_setting(&state), Some(0));

    // The arrows go through the settings, not the workspaces.
    let workspace = state.selected();
    press(&mut state, &[Key::Down, Key::Down, Key::Down]);
    assert_eq!(state.selected(), workspace);
    assert_eq!(selected_setting(&state), Some(2));
    press(&mut state, &[Key::Up]);
    assert_eq!(selected_setting(&state), Some(1));

    assert_eq!(press(&mut state, &[Key::Right]), Some(step(2, 1)));
    assert_eq!(press(&mut state, &[Key::Left]), Some(step(2, -1)));
    assert_eq!(press(&mut state, &[Key::ShiftLeft]), Some(step(2, -5)));
    assert_eq!(
      press(&mut state, &[Key::End, Key::Space]),
      Some(step(3, 1))
    );
    assert_eq!(
      press(&mut state, &[Key::Home, Key::Backspace]),
      Some(settings(OverviewSettingsAction::Revert(OverviewSettingId(
        1
      ))))
    );
    assert_eq!(
      press(&mut state, &[Key::CtrlBackspace]),
      Some(settings(OverviewSettingsAction::RevertAll))
    );
    assert_eq!(
      press(&mut state, &[Key::Enter]),
      Some(settings(OverviewSettingsAction::Save))
    );

    // Typing doesn't search while it is open.
    press(&mut state, &typed("ed"));
    assert!(!state.is_searching());

    // `Tab` goes on to the next layout, whose settings it then lists.
    press(&mut state, &[Key::Tab]);
    assert_eq!(state.settings_layout(), Some(1));
    press(&mut state, &[Key::BackTab]);
    assert_eq!(state.settings_layout(), Some(0));

    // `Escape` closes it, not the overview, and the arrows go through the
    // workspaces again.
    assert_eq!(press(&mut state, &[Key::Escape]), None);
    assert_eq!(state.settings_layout(), None);
    assert_eq!(selected_setting(&state), None);
    press(&mut state, &[Key::Right]);
    assert_eq!(state.selected(), workspace + 1);

    // `F2` closes it too.
    press(&mut state, &[Key::F2, Key::F2]);
    assert_eq!(state.settings_layout(), None);
  }

  #[test]
  fn the_settings_selection_stays_on_its_setting() {
    let mut state = interaction();
    press(&mut state, &[Key::F2]);
    state.sync_settings(Some(panel(&[1, 2, 3, 4])));
    press(&mut state, &[Key::Down, Key::Down]);
    assert_eq!(selected_setting(&state), Some(2));

    // Rows before it went: it stays on setting 3.
    state.sync_settings(Some(panel(&[1, 3, 4])));
    assert_eq!(selected_setting(&state), Some(1));
    assert_eq!(press(&mut state, &[Key::Right]), Some(step(3, 1)));

    // Its own row went: about where it was.
    state.sync_settings(Some(panel(&[1, 2])));
    assert_eq!(selected_setting(&state), Some(1));
    assert_eq!(press(&mut state, &[Key::Right]), Some(step(2, 1)));
    state.sync_settings(Some(panel(&[7])));
    assert_eq!(press(&mut state, &[Key::Right]), Some(step(7, 1)));
  }

  #[test]
  fn clicks_on_the_settings_panel_select_and_step() {
    let workspaces = workspaces();
    let mut state = interaction();
    let click = |state: &mut Interaction, part: SettingsPart| {
      let hit = Hit {
        control: Some(Control::Setting(part)),
        ..Hit::default()
      };
      state.mouse_down((0.0, 0.0), hit);
      state.mouse_up(&workspaces)
    };
    press(&mut state, &[Key::F2]);
    state.sync_settings(Some(panel(&[1, 2, 3])));

    assert_eq!(click(&mut state, SettingsPart::Row(2)), None);
    assert_eq!(selected_setting(&state), Some(2));
    assert_eq!(
      click(&mut state, SettingsPart::Arrow(true)),
      Some(step(3, 1))
    );
    assert_eq!(
      click(&mut state, SettingsPart::Arrow(false)),
      Some(step(3, -1))
    );

    // The panel's background does nothing, the overview staying open.
    assert_eq!(click(&mut state, SettingsPart::Panel), None);
    assert_eq!(state.settings_layout(), Some(0));
  }

  #[test]
  fn f1_toggles_the_shortcut_sheet() {
    let workspaces = workspaces();
    let mut state = interaction();

    press(&mut state, &[Key::F1]);
    assert!(state.focus(0, &workspaces).shortcuts.is_some());

    // Escape closes the sheet, not the overview.
    assert_eq!(press(&mut state, &[Key::Escape]), None);
    assert_eq!(state.focus(0, &workspaces).shortcuts, None);

    press(&mut state, &[Key::F1, Key::F1]);
    assert!(!state.shows_shortcuts);

    // Any other key closes it and does what it does.
    press(&mut state, &[Key::F1, Key::Right]);
    assert!(!state.shows_shortcuts);
    assert_eq!(state.selected(), 2);
  }

  #[test]
  fn clicking_the_search_line_searches_or_shows_the_shortcuts() {
    let workspaces = workspaces();
    let mut state = interaction();
    let click = |state: &mut Interaction, hit: Hit| {
      state.mouse_down((0.0, 0.0), hit);
      state.mouse_up(&workspaces)
    };
    let control = |control| Hit {
      control: Some(control),
      ..Hit::default()
    };

    assert_eq!(click(&mut state, control(Control::Shortcuts)), None);
    assert!(state.shows_shortcuts);
    assert_eq!(click(&mut state, control(Control::Shortcuts)), None);
    assert!(!state.shows_shortcuts);

    // A click on the field changes nothing: typing goes to it anyway.
    press(&mut state, &[Key::Text('e')]);
    let before = state.search_field(&workspaces);
    assert_eq!(click(&mut state, control(Control::Search)), None);
    assert_eq!(state.search_field(&workspaces), before);

    // A click on a row goes to its match.
    assert_eq!(
      click(&mut state, control(Control::Result(21))),
      Some(focus_window(21))
    );

    // While the sheet is open, a click anywhere only closes it.
    press(&mut state, &[Key::Escape, Key::F1]);
    assert_eq!(click(&mut state, Hit::default()), None);
    assert!(!state.shows_shortcuts);
    assert_eq!(
      click(&mut state, Hit::default()),
      Some(OverviewAction::Cancel)
    );
  }

  /// The close button on a window closes it, and nothing more: no drag
  /// starts from it, and the overview stays open.
  #[test]
  fn clicking_a_close_button_closes_its_window() {
    let workspaces = workspaces();
    let mut state = interaction();
    let close = Hit {
      control: Some(Control::Close(12)),
      ..Hit::default()
    };

    state.mouse_down((0.0, 0.0), close);
    assert!(!state.mouse_move((40.0, 40.0), close, true));
    assert_eq!(
      state.mouse_up(&workspaces),
      Some(OverviewAction::CloseWindow(12))
    );
  }

  #[test]
  fn picks_carry_the_monitor_they_were_picked_on() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);
    let focus = |name: &str, monitor| OverviewAction::FocusWorkspace {
      name: name.to_string(),
      monitor,
    };

    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Alt('-')]),
      Some(focus("special", 1))
    );
    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Alt('4')]),
      Some(focus("4", 2)),
      "where its card is"
    );

    state.activate(1);
    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Alt('-')]),
      Some(focus("special", 2))
    );

    state.digit_workspaces = vec!["7".to_string()];
    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Alt('7')]),
      Some(focus("7", 2)),
      "without a card, where the keyboard is"
    );
  }

  #[test]
  fn digits_by_position_count_on_the_screen_with_the_keyboard() {
    let mut screens = two_screens();
    for (workspace, name) in screens
      .iter_mut()
      .flat_map(|screen| &mut screen.workspaces)
      .filter(|workspace| !workspace.is_special)
      .zip(["web", "code", "chat", "mail"])
    {
      workspace.name = name.to_string();
    }
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    state.activate(1);
    assert_eq!(
      press_on(&mut state, &workspaces, &[Key::Alt('2')]),
      Some(OverviewAction::FocusWorkspace {
        name: "mail".to_string(),
        monitor: 2,
      })
    );
  }

  #[test]
  fn a_window_dragged_onto_another_screen_moves_there() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);
    let grab = Hit {
      workspace: Some(0),
      window: Some(11),
      control: None,
      point: None,
    };

    state.mouse_down((100.0, 100.0), grab);
    state.mouse_move(
      (2400.0, 100.0),
      Hit {
        workspace: Some(4),
        window: None,
        control: None,
        point: None,
      },
      true,
    );
    assert_eq!(state.drop_target(), Some(4));
    assert_eq!(
      state.mouse_up(&workspaces),
      Some(OverviewAction::MoveWindow {
        hwnd: 11,
        workspace: "4".to_string(),
        monitor: 2,
      })
    );
  }

  #[test]
  fn a_special_window_dropped_on_another_special_card_moves_nothing() {
    let mut screens = two_screens();
    for screen in &mut screens {
      let special = screen.workspaces.last_mut().expect("special");
      special.windows =
        vec![window(51, "Notes", Rect::from_xy(0, 0, 1920, 1000))];
    }
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    state.mouse_down(
      (100.0, 100.0),
      Hit {
        workspace: Some(2),
        window: Some(51),
        control: None,
        point: None,
      },
    );
    state.mouse_move(
      (2400.0, 900.0),
      Hit {
        workspace: Some(5),
        window: None,
        control: None,
        point: None,
      },
      true,
    );
    assert_eq!(state.mouse_up(&workspaces), None);
  }

  #[test]
  fn activating_a_screen_leaves_picking_a_window() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(&mut state, &workspaces, &[Key::Down]);
    assert_eq!(state.mode, Mode::Windows);

    assert!(state.activate(1));
    assert_eq!((state.active, state.selected()), (1, 3));
    assert_eq!(state.mode, Mode::Spaces);
    assert_eq!(state.selected_window, None);
    assert!(!state.activate(1), "already there");
  }

  #[test]
  fn each_screen_sees_the_interaction_in_its_own_indices() {
    let screens = two_screens();
    let workspaces = all_workspaces(&screens);
    let mut state =
      Interaction::new(&screens, OverviewLayoutMode::activities(), 6.0);

    press_on(
      &mut state,
      &workspaces,
      &[
        Key::Space,
        Key::Space,
        Key::Right,
        Key::Right,
        Key::Right,
        Key::Right,
      ],
    );
    let (left, right) =
      (state.focus(0, &workspaces), state.focus(1, &workspaces));

    assert!(!left.is_active && right.is_active);
    assert_eq!((left.selected, left.mode), (2, Mode::Spaces));
    assert_eq!((right.selected, right.mode), (1, Mode::Carrying));
    assert_eq!((left.drop, right.drop), (None, Some(1)));
    assert_eq!(left.floating, Some(11), "lifted on every screen");
    assert_eq!(left.search, SearchField::default());
  }

  #[test]
  fn sync_keeps_each_screen_on_its_workspace() {
    let old_screens = two_screens();
    let old = all_workspaces(&old_screens);
    let mut state = Interaction::new(
      &old_screens,
      OverviewLayoutMode::activities(),
      6.0,
    );
    press_on(
      &mut state,
      &old,
      &[Key::Right, Key::Right, Key::Right, Key::Right],
    );
    assert_eq!(state.selected(), 4);

    // A workspace shows up on the left, moving the right one's cards.
    let mut screens = two_screens();
    screens[0].workspaces.insert(0, card("0"));
    state.sync(&old, &screens);

    assert_eq!((state.active, state.selected()), (1, 5), "still on 4");
    assert_eq!(state.screens[0].shown, 3, "still on the special one");

    // The right monitor goes away.
    let old = all_workspaces(&screens);
    screens.truncate(1);
    state.sync(&old, &screens);
    assert_eq!((state.active, state.selected()), (0, 3));
  }
}
