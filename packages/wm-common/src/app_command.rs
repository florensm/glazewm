use std::{iter, path::PathBuf};

use clap::{error::KindFormatter, Args, Parser, ValueEnum};
use serde::{Deserialize, Deserializer, Serialize};
use tracing::Level;
use uuid::Uuid;
use wm_platform::{
  Delta, Direction, LengthValue, MonitorSelector, OpacityValue,
};

use crate::{ColumnDisplay, Layout, TilingDirection};

const VERSION: &str = env!("VERSION_NUMBER");

#[derive(Clone, Debug, Parser)]
#[clap(name = "glazewm", author, version = VERSION, about, long_about = None)]
pub enum AppCommand {
  /// Starts the window manager.
  Start {
    /// Custom path to user config file.
    ///
    /// The default path is `%userprofile%/.glzr/glazewm/config.yaml`
    #[clap(short = 'c', long = "config", value_hint = clap::ValueHint::FilePath)]
    config_path: Option<PathBuf>,

    #[clap(flatten)]
    verbosity: Verbosity,
  },

  /// Retrieves and outputs a specific part of the window manager's state.
  ///
  /// Requires an already running instance of the window manager.
  #[clap(alias = "q")]
  Query {
    #[clap(subcommand)]
    command: QueryCommand,
  },

  /// Invokes a window manager command.
  ///
  /// Requires an already running instance of the window manager.
  #[clap(alias = "c")]
  Command {
    #[clap(long = "id")]
    subject_container_id: Option<Uuid>,

    #[clap(subcommand)]
    command: InvokeCommand,
  },

  /// Subscribes to one or more WM events (e.g. `window_close`), and
  /// continuously outputs the incoming events.
  ///
  /// Requires an already running instance of the window manager.
  Sub {
    /// WM event(s) to subscribe to.
    #[clap(short = 'e', long, value_enum, num_args = 1..)]
    events: Vec<SubscribableEvent>,
  },

  /// Unsubscribes from a prior event subscription.
  ///
  /// Requires an already running instance of the window manager.
  Unsub {
    /// Subscription ID to unsubscribe from.
    #[clap(long = "id")]
    subscription_id: Uuid,
  },
}

impl AppCommand {
  /// Parses `AppCommand` from command line arguments.
  ///
  /// Defaults to `AppCommand::Start` if no arguments are provided.
  #[must_use]
  pub fn parse_with_default(args: &Vec<String>) -> Self {
    if args.len() == 1 {
      AppCommand::Start {
        config_path: None,
        verbosity: Verbosity {
          verbose: false,
          quiet: false,
        },
      }
    } else {
      AppCommand::parse_from(args)
    }
  }
}

/// Verbosity flags to be used with `#[command(flatten)]`.
#[derive(Args, Clone, Debug)]
#[clap(about = None, long_about = None)]
pub struct Verbosity {
  /// Enables verbose logging.
  #[clap(short = 'v', long, action)]
  verbose: bool,

  /// Disables logging.
  #[clap(short = 'q', long, action, conflicts_with = "verbose")]
  quiet: bool,
}

impl Verbosity {
  /// Gets the log level based on the verbosity flags.
  #[must_use]
  pub fn level(&self) -> Level {
    match (self.verbose, self.quiet) {
      (true, _) => Level::DEBUG,
      (_, true) => Level::ERROR,
      _ => Level::INFO,
    }
  }
}

#[derive(Clone, Debug, Parser)]
pub enum QueryCommand {
  /// Outputs metadata about the application (e.g. version number).
  AppMetadata,
  /// Outputs the active binding modes.
  BindingModes,
  /// Outputs the focused container (either a window or an empty
  /// workspace).
  Focused,
  /// Outputs the tiling direction of the focused container.
  TilingDirection,
  /// Outputs all monitors.
  Monitors,
  /// Outputs all windows.
  Windows,
  /// Outputs all active workspaces.
  Workspaces,
  /// Outputs whether the window manager is paused.
  Paused,
}

#[derive(Clone, Debug, PartialEq, ValueEnum)]
#[clap(rename_all = "snake_case")]
pub enum SubscribableEvent {
  All,
  ApplicationExiting,
  BindingModesChanged,
  FocusChanged,
  FocusedContainerMoved,
  MonitorAdded,
  MonitorUpdated,
  MonitorRemoved,
  TilingDirectionChanged,
  LayoutChanged,
  UserConfigChanged,
  WindowManaged,
  WindowUnmanaged,
  WindowUrgencyChanged,
  WorkspaceActivated,
  WorkspaceDeactivated,
  WorkspaceUpdated,
  PauseChanged,
}

#[derive(Clone, Debug, Parser, PartialEq, Serialize)]
pub enum InvokeCommand {
  AdjustBorders(InvokeAdjustBordersCommand),
  Close,
  Focus(InvokeFocusCommand),
  /// Marker command for window rules that forces matching windows to be
  /// managed, bypassing the built-in manageability checks (e.g. the
  /// `WS_EX_TOOLWINDOW` style check on Windows).
  ///
  /// Evaluated *before* a window is managed; running it against an
  /// already-managed window is a no-op.
  ForceManage,
  Ignore,
  Move(InvokeMoveCommand),
  MoveWorkspace {
    #[clap(long)]
    direction: Direction,
  },
  Position(InvokePositionCommand),
  Resize(InvokeResizeCommand),
  UpdateWorkspaceConfig {
    #[clap(long, allow_hyphen_values = true)]
    workspace: Option<String>,
    #[clap(flatten)]
    new_config: InvokeUpdateWorkspaceConfig,
  },
  SetFloating {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    centered: Option<bool>,

    #[clap(long, allow_hyphen_values = true)]
    x_pos: Option<i32>,

    #[clap(long, allow_hyphen_values = true)]
    y_pos: Option<i32>,

    #[clap(long, allow_hyphen_values = true)]
    width: Option<LengthValue>,

    #[clap(long, allow_hyphen_values = true)]
    height: Option<LengthValue>,
  },
  SetFullscreen {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    maximized: Option<bool>,
  },
  SetMinimized,
  SetTiling,
  /// Marks the window as having requested attention, or clears it with
  /// `--urgent=false`.
  ///
  /// Useful from a window rule, to flag windows that signal in ways the
  /// WM can't observe (e.g. a title change).
  SetUrgency {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    urgent: Option<bool>,
  },
  SetTitleBarVisibility {
    #[clap(required = true, value_enum)]
    visibility: TitleBarVisibility,
  },
  SetTransparency(SetTransparencyCommand),
  ShellExec {
    #[clap(long, action)]
    hide_window: bool,

    #[clap(required = true, trailing_var_arg = true)]
    command: Vec<String>,
  },
  // Reuse `InvokeResizeCommand` struct.
  Size(InvokeResizeCommand),
  ToggleFloating {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    centered: Option<bool>,
  },
  ToggleFullscreen {
    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    shown_on_top: Option<bool>,

    #[clap(long, default_missing_value = "true", require_equals = true, num_args = 0..=1)]
    maximized: Option<bool>,
  },
  ToggleMinimized,
  /// Opens the overview of every monitor's workspaces, or closes it if
  /// open.
  ToggleOverview {
    /// The preset of `overview.presets` to show, in place of
    /// `overview.preset`.
    #[clap(long)]
    preset: Option<String>,

    /// Named a layout of the old overview. Ignored, but still parsed so
    /// that configs with it load.
    #[clap(long, hide = true)]
    layout: Option<String>,
  },
  ToggleTiling,
  /// Toggle the focused tiling window into or out of a stack container.
  ToggleStack,
  /// Keep the window usable while it is in a stack and its app shows a
  /// blocking popup. Meant for window rules.
  StayInteractive,
  /// Take the window out of its stack as a floating window.
  FloatOutOfStack,
  /// Put all tiling windows of the workspace into one stack.
  StackAll,
  /// Take apart every stack on the workspace.
  UnstackAll,
  /// Move the active tab one position right (or left), wrapping around.
  MoveStackTab {
    #[clap(long, default_value_t = false)]
    prev: bool,
  },
  /// Cycle focus to the next or previous window within the parent stack.
  CycleStackFocus {
    #[clap(long, default_value_t = false)]
    prev: bool,
  },
  /// Focus the stack child at a specific zero-based index.
  FocusStackIndex {
    #[clap(long)]
    index: usize,
  },
  /// Absorb the adjacent tiling neighbor in the given direction into a
  /// stack with the focused window.
  StackAbsorbNeighbor {
    #[clap(long)]
    direction: Direction,
  },
  /// Move the focused tiling window into the named stack on the current
  /// workspace. Creates a new named stack if none exists yet.
  MoveToStack {
    #[clap(long)]
    name: String,
  },
  ToggleTilingDirection,
  SetTilingDirection {
    #[clap(required = true)]
    tiling_direction: TilingDirection,
  },
  /// Change the layout of the focused workspace.
  SetLayout {
    #[clap(required = true)]
    layout: Layout,
  },
  /// Set the width of the focused column of a scrolling layout to the
  /// next of `layouts.scrolling.preset_column_widths`, wrapping around.
  #[clap(alias = "switch-preset-column-width")]
  CycleColumnWidth {
    /// Go to the previous preset instead.
    #[clap(long, action)]
    back: bool,
  },
  /// Set the height of the focused window in its scrolling layout column
  /// to the next of `layouts.scrolling.preset_window_heights`, wrapping
  /// around.
  #[clap(alias = "switch-preset-window-height")]
  CycleWindowHeight {
    /// Go to the previous preset instead.
    #[clap(long, action)]
    back: bool,
  },
  /// Give the focused window an equal share of its column's height again.
  ResetWindowHeight,
  /// Make the focused column as wide as the workspace, or back to its
  /// width before.
  MaximizeColumn,
  /// Widen the focused column to fill the room the columns on screen
  /// leave.
  ExpandColumnToAvailableWidth,
  /// Scroll the focused column to the middle of the workspace.
  CenterColumn,
  /// Scroll the columns fully on screen to the middle of the workspace.
  CenterVisibleColumns,
  /// Move the focused window into the neighbouring column, or out of its
  /// column into a new one if it shares it.
  ConsumeOrExpelWindow {
    #[clap(long)]
    direction: Direction,
  },
  /// Move the top window of the column right of the focused one into it.
  ConsumeWindowIntoColumn,
  /// Move the bottom window of the focused column into a new column right
  /// of it.
  ExpelWindowFromColumn,
  /// Swap the focused window with the focused window of the neighbouring
  /// column.
  SwapWindow {
    #[clap(long)]
    direction: Direction,
  },
  /// Switch the focused column between showing its windows stacked and as
  /// tabs.
  ToggleColumnTabbedDisplay,
  /// Show the focused column's windows stacked or as tabs.
  SetColumnDisplay {
    #[clap(required = true)]
    display: ColumnDisplay,
  },
  WmCycleFocus {
    #[clap(long, default_value_t = false)]
    omit_floating: bool,

    #[clap(long, default_value_t = false)]
    omit_fullscreen: bool,

    #[clap(long, default_value_t = true)]
    omit_minimized: bool,

    #[clap(long, default_value_t = false)]
    omit_tiling: bool,
  },
  WmDisableBindingMode {
    #[clap(long)]
    name: String,
  },
  WmEnableBindingMode {
    #[clap(long)]
    name: String,
  },
  WmExit,
  WmRedraw,
  WmReloadConfig,
  WmTogglePause,
}

impl<'de> Deserialize<'de> for InvokeCommand {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>,
  {
    // Clap expects an array of string slices where the first argument is
    // the binary name/path. When deserializing commands from the user
    // config, we therefore have to prepend an additional empty argument.
    let unparsed = String::deserialize(deserializer)?;
    let unparsed_split = iter::once("").chain(unparsed.split_whitespace());

    InvokeCommand::try_parse_from(unparsed_split).map_err(|err| {
      // Format the error message and remove the "error: " prefix.
      let err_msg = err.apply::<KindFormatter>().to_string();
      serde::de::Error::custom(err_msg.trim_start_matches("error: "))
    })
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, ValueEnum)]
#[clap(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum TitleBarVisibility {
  Shown,
  Hidden,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeAdjustBordersCommand {
  #[clap(long, allow_hyphen_values = true)]
  pub top: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub right: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub bottom: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub left: Option<LengthValue>,
}

#[derive(Args, Clone, Debug, Default, PartialEq, Serialize)]
#[group(required = true, multiple = false)]
#[allow(clippy::struct_excessive_bools)]
pub struct InvokeFocusCommand {
  #[clap(long)]
  pub direction: Option<Direction>,

  #[clap(long)]
  pub container_id: Option<Uuid>,

  #[clap(long)]
  pub workspace_in_direction: Option<Direction>,

  #[clap(long)]
  pub workspace: Option<String>,

  /// Focus a monitor, by its number from 0 left to right or a name of its
  /// device.
  #[clap(long)]
  pub monitor: Option<MonitorSelector>,

  #[clap(long)]
  pub next_active_workspace: bool,

  #[clap(long)]
  pub prev_active_workspace: bool,

  #[clap(long)]
  pub next_workspace: bool,

  #[clap(long)]
  pub prev_workspace: bool,

  #[clap(long)]
  pub next_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub prev_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub recent_workspace: bool,

  /// Focus the first workspace without any windows, creating one if
  /// dynamic workspaces are enabled and none is available.
  #[clap(long)]
  pub next_empty_workspace: bool,

  /// Focus the window that most recently requested attention, switching
  /// to its workspace if needed.
  #[clap(long)]
  pub urgent_window: bool,

  /// Summon the special workspace to the focused monitor and focus it, or
  /// go back to the previous workspace when it is already focused.
  #[clap(long)]
  pub special_workspace: bool,

  /// Focus the first column of the focused workspace's scrolling layout,
  /// scrolling it into view.
  #[clap(long)]
  pub first_column: bool,

  /// Focus the last column of the focused workspace's scrolling layout,
  /// scrolling it into view.
  #[clap(long)]
  pub last_column: bool,

  /// Focus the column at this position (from 1) in the focused
  /// workspace's scrolling layout.
  #[clap(long)]
  pub column: Option<usize>,

  /// Focus the column right of the focused one, or the first after the
  /// last.
  #[clap(long)]
  pub next_column: bool,

  /// Focus the column left of the focused one, or the last before the
  /// first.
  #[clap(long)]
  pub prev_column: bool,

  /// Focus the window at this position (from 1, top to bottom) in the
  /// focused column.
  #[clap(long)]
  pub window_in_column: Option<usize>,

  /// Focus the top window of the focused column.
  #[clap(long)]
  pub column_top: bool,

  /// Focus the bottom window of the focused column.
  #[clap(long)]
  pub column_bottom: bool,
}

#[derive(Args, Clone, Debug, Default, PartialEq, Serialize)]
#[group(required = true, multiple = false)]
#[allow(clippy::struct_excessive_bools)]
pub struct InvokeMoveCommand {
  /// Direction to move the window.
  #[clap(long)]
  pub direction: Option<Direction>,

  /// Move window to workspace in specified direction.
  #[clap(long)]
  pub workspace_in_direction: Option<Direction>,

  /// Name of workspace to move the window.
  #[clap(long)]
  pub workspace: Option<String>,

  #[clap(long)]
  pub next_active_workspace: bool,

  #[clap(long)]
  pub prev_active_workspace: bool,

  #[clap(long)]
  pub next_workspace: bool,

  #[clap(long)]
  pub prev_workspace: bool,

  #[clap(long)]
  pub next_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub prev_active_workspace_on_monitor: bool,

  #[clap(long)]
  pub recent_workspace: bool,

  /// Move the window to the first workspace without any windows, creating
  /// one if dynamic workspaces are enabled and none is available.
  #[clap(long)]
  pub next_empty_workspace: bool,

  /// Move the window to the special workspace, or back out of it to the
  /// previous workspace.
  #[clap(long)]
  pub special_workspace: bool,

  /// Move the focused column to the start of its scrolling layout's
  /// strip.
  #[clap(long)]
  pub first_column: bool,

  /// Move the focused column to the end of its scrolling layout's strip.
  #[clap(long)]
  pub last_column: bool,

  /// Move the focused column to this position (from 1) on its scrolling
  /// layout's strip.
  #[clap(long)]
  pub column: Option<usize>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeResizeCommand {
  #[clap(long, allow_hyphen_values = true)]
  pub width: Option<LengthValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub height: Option<LengthValue>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct SetTransparencyCommand {
  #[clap(long)]
  pub opacity: Option<OpacityValue>,

  #[clap(long, allow_hyphen_values = true)]
  pub opacity_delta: Option<Delta<OpacityValue>>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokePositionCommand {
  #[clap(long, action)]
  pub centered: bool,

  #[clap(long, allow_hyphen_values = true)]
  pub x_pos: Option<i32>,

  #[clap(long, allow_hyphen_values = true)]
  pub y_pos: Option<i32>,
}

#[derive(Args, Clone, Debug, PartialEq, Serialize)]
#[group(required = true, multiple = true)]
pub struct InvokeUpdateWorkspaceConfig {
  #[clap(long, allow_hyphen_values = true)]
  pub name: Option<String>,

  #[clap(long, allow_hyphen_values = true)]
  pub display_name: Option<String>,

  #[clap(long)]
  pub bind_to_monitor: Option<MonitorSelector>,

  #[clap(long)]
  pub keep_alive: Option<bool>,
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_force_manage_command() {
    let command = InvokeCommand::try_parse_from(["", "force-manage"])
      .expect("Failed to parse `force-manage` command.");

    assert_eq!(command, InvokeCommand::ForceManage);
  }

  #[test]
  fn parses_toggle_overview() {
    let parse = |args: &[&str]| {
      InvokeCommand::try_parse_from(
        std::iter::once("").chain(args.iter().copied()),
      )
    };

    assert_eq!(
      parse(&["toggle-overview"]).unwrap(),
      InvokeCommand::ToggleOverview {
        preset: None,
        layout: None
      }
    );
    assert_eq!(
      parse(&["toggle-overview", "--preset", "shelf"]).unwrap(),
      InvokeCommand::ToggleOverview {
        preset: Some("shelf".to_string()),
        layout: None
      }
    );
    // Keybindings of the old overview still parse.
    assert!(parse(&["toggle-overview", "--layout", "activities"]).is_ok());
  }

  #[test]
  fn parses_column_commands() {
    let parse = |args: &[&str]| {
      InvokeCommand::try_parse_from(
        std::iter::once("").chain(args.iter().copied()),
      )
    };

    assert_eq!(
      parse(&["cycle-column-width", "--back"]).unwrap(),
      InvokeCommand::CycleColumnWidth { back: true }
    );
    assert_eq!(
      parse(&["switch-preset-column-width"]).unwrap(),
      InvokeCommand::CycleColumnWidth { back: false }
    );
    assert_eq!(
      parse(&["consume-or-expel-window", "--direction", "left"]).unwrap(),
      InvokeCommand::ConsumeOrExpelWindow {
        direction: Direction::Left
      }
    );
    assert_eq!(
      parse(&["set-column-display", "tabbed"]).unwrap(),
      InvokeCommand::SetColumnDisplay {
        display: ColumnDisplay::Tabbed
      }
    );
    assert!(matches!(
      parse(&["focus", "--column", "3"]).unwrap(),
      InvokeCommand::Focus(InvokeFocusCommand {
        column: Some(3),
        ..
      })
    ));
    assert!(matches!(
      parse(&["move", "--last-column"]).unwrap(),
      InvokeCommand::Move(InvokeMoveCommand {
        last_column: true,
        ..
      })
    ));
  }

  #[test]
  fn parses_monitors_by_number_and_name() {
    let monitor = |text: &str| {
      let args = ["", "focus", "--monitor", text];
      match InvokeCommand::try_parse_from(args) {
        Ok(InvokeCommand::Focus(focus)) => focus.monitor,
        _ => None,
      }
    };

    assert_eq!(monitor("1"), Some(MonitorSelector::Number(1)));
    assert_eq!(
      monitor("DEL40A3"),
      Some(MonitorSelector::Name("DEL40A3".to_string()))
    );
  }

  #[test]
  fn parses_set_layout_command() {
    let command =
      InvokeCommand::try_parse_from(["", "set-layout", "scrolling"])
        .expect("Failed to parse `set-layout` command.");

    assert_eq!(
      command,
      InvokeCommand::SetLayout {
        layout: Layout::Scrolling
      }
    );
    assert!(
      InvokeCommand::try_parse_from(["", "set-layout", "bsp"]).is_err()
    );
  }
}
