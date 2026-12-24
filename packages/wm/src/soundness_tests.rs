//! Random sequences of commands, drags and window events, after each of
//! which the container tree has to be sound, and every window that changed
//! on screen queued for redraw.
//!
//! Runs on mock windows and touches no real one.

use std::{
  collections::{HashMap, HashSet},
  fmt::Write,
  mem::ManuallyDrop,
  panic::{catch_unwind, AssertUnwindSafe},
};

use anyhow::{bail, ensure, Context};
use uuid::Uuid;
use wm_common::{
  ActiveDrag, ActiveDragOperation, DisplayState, FloatingStateConfig,
  InvokeCommand, Layout, TilingDirection, WindowState,
};
use wm_platform::{Point, Rect, ResizeEdges};

use crate::{
  commands::{
    container::{attach_container, set_focused_descendant},
    monitor::{move_bounded_workspaces_to_new_monitor, remove_monitor},
    window::{match_stack_tabs, unmanage_window, update_window_state},
  },
  drop_indicator::landing_rect,
  events::{
    float_for_drag, handle_window_moved_or_resized_end,
    place_tiling_window,
  },
  layout::{
    self,
    edge_resize::drag_tiling_edges,
    is_shown,
    scrolling::{column_workspace, sync_scroll_offsets},
    target_rect,
    window_drop::dragged_tile,
    Insertion,
  },
  models::{
    tile_of, Container, Monitor, NonTilingWindow, TilingWindow,
    WindowContainer, Workspace,
  },
  test_utils::{
    is_near, mock_config_with, mock_inner_gaps, mock_right_monitor,
    mock_workspace_configs, MOCK_MONITOR_HEIGHT, MOCK_MONITOR_WIDTH,
  },
  traits::{
    CommonGetters, PositionGetters, TilingDirectionGetters,
    TilingSizeGetters, WindowGetters, MIN_TILING_SIZE,
  },
  user_config::UserConfig,
  wm::WindowManager,
  wm_state::WmState,
};

/// How many sequences are tried. Worth raising after a change to how the
/// tree is kept: rare faults take thousands to find.
const SEQUENCES: u64 = 40;

const STEPS: usize = 80;

const MAX_WINDOWS: usize = 10;

const COMMANDS: &[&str] = &[
  "focus --direction left",
  "focus --direction right",
  "focus --direction up",
  "focus --direction down",
  "focus --workspace 1",
  "focus --workspace 2",
  "focus --workspace 3",
  "focus --next-active-workspace",
  "focus --prev-active-workspace",
  "focus --next-workspace",
  "focus --recent-workspace",
  "focus --next-empty-workspace",
  "focus --special-workspace",
  "focus --workspace-in-direction left",
  "focus --workspace-in-direction right",
  "focus --monitor 0",
  "focus --next-active-workspace-on-monitor",
  "focus --first-column",
  "focus --last-column",
  "focus --column 2",
  "focus --next-column",
  "focus --window-in-column 2",
  "focus --column-top",
  "focus --column-bottom",
  "move --direction left",
  "move --direction right",
  "move --direction up",
  "move --direction down",
  "move --workspace 1",
  "move --workspace 2",
  "move --workspace 3",
  "move --next-active-workspace",
  "move --next-empty-workspace",
  "move --recent-workspace",
  "move --special-workspace",
  "move --workspace-in-direction right",
  "move --first-column",
  "move --last-column",
  "move --column 2",
  "move-workspace --direction left",
  "move-workspace --direction right",
  "position --centered",
  "position --x-pos 40 --y-pos 30",
  "resize --width +10%",
  "resize --width -10%",
  "resize --height +10%",
  "resize --height -10%",
  "resize --width +90%",
  "resize --width -90%",
  "resize --height +90%",
  "resize --height -90%",
  "size --width 30%",
  "size --width 100%",
  "size --height 60%",
  "set-floating",
  "set-fullscreen",
  "set-tiling",
  "toggle-floating",
  "toggle-fullscreen",
  "toggle-tiling",
  "toggle-minimized",
  "toggle-stack",
  "float-out-of-stack",
  "stack-all",
  "unstack-all",
  "move-stack-tab",
  "move-stack-tab --prev",
  "cycle-stack-focus",
  "cycle-stack-focus --prev",
  "focus-stack-index --index 1",
  "stack-absorb-neighbor --direction left",
  "stack-absorb-neighbor --direction right",
  "stack-absorb-neighbor --direction up",
  "stack-absorb-neighbor --direction down",
  "move-to-stack --name web",
  "toggle-tiling-direction",
  "set-tiling-direction horizontal",
  "set-tiling-direction vertical",
  "set-layout split",
  "set-layout dwindle",
  "set-layout scrolling",
  "cycle-column-width",
  "cycle-column-width --back",
  "cycle-window-height",
  "reset-window-height",
  "maximize-column",
  "expand-column-to-available-width",
  "center-column",
  "center-visible-columns",
  "consume-or-expel-window --direction left",
  "consume-or-expel-window --direction right",
  "consume-window-into-column",
  "expel-window-from-column",
  "swap-window --direction left",
  "swap-window --direction right",
  "toggle-column-tabbed-display",
  "set-column-display tabbed",
  "set-column-display normal",
  "wm-cycle-focus",
];

#[test]
fn any_sequence_of_steps_keeps_the_layout_sound() {
  for sequence in 0..SEQUENCES {
    let mut random = Random(sequence);
    let steps = (0..STEPS).map(|_| random.step()).collect::<Vec<_>>();

    if let Err(failure) = run(&steps) {
      let Failure { fault, log } = shortest_failure(steps, failure);
      panic!("{fault}, in:\n{log}");
    }
  }
}

struct Failure {
  fault: String,

  /// What was done, each with the tree it led to.
  log: String,
}

fn run(steps: &[Step]) -> Result<(), Failure> {
  let mut world = World::new();

  for step in steps {
    let result = catch_unwind(AssertUnwindSafe(|| world.run(*step)));

    let fault = match result {
      Ok(Ok(())) => continue,
      Ok(Err(err)) => format!("{err:#}"),
      Err(_) => "Panicked".to_string(),
    };
    return Err(Failure {
      fault,
      log: world.log,
    });
  }

  Ok(())
}

/// Leaves out every step that the failure of `steps` doesn't need.
fn shortest_failure(mut steps: Vec<Step>, failure: Failure) -> Failure {
  let mut shortest = failure;
  let mut size = steps.len() / 2;

  while size > 0 {
    let mut start = 0;
    while start < steps.len() {
      let mut fewer = steps.clone();
      fewer.drain(start..(start + size).min(steps.len()));

      match run(&fewer) {
        Err(failure) if failure.fault == shortest.fault => {
          steps = fewer;
          shortest = failure;
        }
        _ => start += size,
      }
    }
    size /= 2;
  }

  shortest
}

/// `SplitMix64`.
struct Random(u64);

impl Random {
  fn next(&mut self) -> u64 {
    self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut bits = self.0;
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    bits ^ (bits >> 31)
  }

  #[allow(clippy::cast_possible_truncation)]
  fn step(&mut self) -> Step {
    let bits = self.next();
    Step {
      kind: (bits % 100) as u8,
      subject: usize::from((bits >> 16) as u16),
      detail: usize::from((bits >> 40) as u16),
    }
  }
}

/// Something to do. What to depends on the windows there are by then, so
/// that a sequence stays valid with some of its steps left out.
#[derive(Clone, Copy)]
struct Step {
  kind: u8,
  subject: usize,
  detail: usize,
}

/// What a window looks like on screen.
#[derive(Clone, Debug, PartialEq)]
struct Look {
  /// `None` if it isn't shown.
  rect: Option<Rect>,
  is_floating: bool,
}

impl Look {
  fn of(window: &WindowContainer) -> Self {
    let is_visible =
      window.state() != WindowState::Minimized && is_shown(window);

    Self {
      rect: is_visible.then(|| window.to_rect().ok()).flatten(),
      is_floating: matches!(window.state(), WindowState::Floating(_)),
    }
  }

  fn is_like(&self, other: &Self) -> bool {
    match (&self.rect, &other.rect) {
      (Some(rect), Some(other_rect)) => {
        self.is_floating == other.is_floating && is_near(rect, other_rect)
      }
      (rect, other_rect) => rect == other_rect,
    }
  }
}

struct World {
  /// Never dropped, which would restore its mock windows via Win32 calls.
  state: ManuallyDrop<WmState>,

  config: UserConfig,

  /// The monitor on the right, while it is plugged in.
  right: Option<Monitor>,

  /// Counts the windows, to name them.
  opened: u8,

  log: String,
}

impl World {
  fn new() -> Self {
    let config = mock_config_with(|value| {
      value.workspaces = mock_workspace_configs(&["1", "2", "3", "4"]);
      value.gaps = mock_inner_gaps();
      value.general.dynamic_workspaces = true;
    });

    let workspace = |name: &str| {
      Workspace::mock()
        .name(name.to_string())
        .gaps_config(mock_inner_gaps())
        .call()
    };
    let left = Monitor::mock().workspaces(vec![workspace("1")]).call();
    let right = mock_right_monitor(vec![workspace("2")]);

    Self {
      state: ManuallyDrop::new(WmState::mock(vec![left, right.clone()])),
      config,
      right: Some(right),
      opened: 0,
      log: String::new(),
    }
  }

  fn run(&mut self, step: Step) -> anyhow::Result<()> {
    match step.kind {
      0..=17 => self.open(step),
      18..=22 => self.close(step),
      23..=30 => self.focus(step),
      31..=36 => self.drag_window(step),
      37..=39 => self.drag_edge(step),
      40 => self.plug_or_unplug_monitor(),
      41 => self.toggle_dynamic_workspaces(),
      _ => self.command(step),
    }
  }

  /// Does `action`, and checks what a sync would make of it.
  fn act(
    &mut self,
    name: &str,
    action: impl FnOnce(&mut Self) -> anyhow::Result<()>,
  ) -> anyhow::Result<()> {
    let before = self.looks();
    let focused = self.state.focused_container();
    let _ = writeln!(self.log, "{name}");

    let result = action(self);
    let _ = writeln!(self.log, "  {}", describe_tree(&self.state));
    result.context("A step failed")?;

    self.check_focus(focused.as_ref())?;
    self.queue_sync()?;
    check_tree(&self.state)?;
    self.check_redraw(&before)?;
    self.settle();
    Ok(())
  }

  /// Checks that focus moved from `focused` only if it was meant to, which
  /// queues that, or if it couldn't stay there.
  fn check_focus(
    &self,
    focused: Option<&Container>,
  ) -> anyhow::Result<()> {
    let pending = &self.state.pending_sync;
    let is_left = focused.is_none_or(|focused| {
      self.state.container_by_id(focused.id()).is_none()
        || focused.is_workspace() && focused.has_children()
    });

    ensure!(
      is_left
        || pending.needs_focus_update()
        || pending.needs_focused_effect_update()
        || self.state.focused_container().as_ref() == focused,
      "Focus moved by itself"
    );
    Ok(())
  }

  /// Queues what a sync itself adds to the redraw, if there would be one.
  fn queue_sync(&mut self) -> anyhow::Result<()> {
    if !self.state.pending_sync.has_changes() {
      return Ok(());
    }

    self.state.queue_layout_changes();

    let pending = &self.state.pending_sync;
    if pending.needs_focus_update()
      || pending.needs_focused_effect_update()
      || !pending.containers_to_redraw().is_empty()
    {
      sync_scroll_offsets(&mut self.state)?;
    }
    Ok(())
  }

  fn check_redraw(
    &self,
    before: &HashMap<Uuid, Look>,
  ) -> anyhow::Result<()> {
    let redrawn = self
      .state
      .windows_to_redraw()
      .iter()
      .map(CommonGetters::id)
      .collect::<HashSet<_>>();

    for window in self.state.windows() {
      let look = Look::of(&window);
      let is_unchanged = match before.get(&window.id()) {
        Some(old) => look.is_like(old),
        None => look.rect.is_none(),
      };

      ensure!(
        is_unchanged
          || redrawn.contains(&window.id())
          || window.active_drag().is_some(),
        "A window changed on screen without being redrawn"
      );
    }
    Ok(())
  }

  /// Leaves the state as a sync does: each redrawn window placed, and
  /// shown or hidden, as the layout says.
  fn settle(&mut self) {
    for window in self.state.windows_to_redraw() {
      window.set_display_state(if is_shown(&window) {
        DisplayState::Shown
      } else {
        DisplayState::Hidden
      });
      if let Ok(target) = target_rect(&window) {
        self
          .state
          .window_target_positions
          .insert(window.id(), target);
      }
    }
    self.state.pending_sync.clear();
  }

  fn looks(&self) -> HashMap<Uuid, Look> {
    self
      .state
      .windows()
      .iter()
      .map(|window| (window.id(), Look::of(window)))
      .collect()
  }

  fn window(&self, id: Uuid) -> anyhow::Result<WindowContainer> {
    self.state.window_by_id(id).context("A window is gone")
  }

  fn pick_shown_window(&self, pick: usize) -> Option<WindowContainer> {
    let shown = self
      .state
      .windows()
      .into_iter()
      .filter(|window| Look::of(window).rect.is_some())
      .collect::<Vec<_>>();
    pick_from(&shown, pick)
  }

  fn pick_shown_tile(&self, pick: usize) -> Option<TilingWindow> {
    let shown = self
      .state
      .windows()
      .into_iter()
      .filter(|window| Look::of(window).rect.is_some())
      .filter_map(|window| TilingWindow::try_from(window).ok())
      .collect::<Vec<_>>();
    pick_from(&shown, pick)
  }

  /// Opens a window as `manage_window` does, which takes a real one.
  fn open(&mut self, step: Step) -> anyhow::Result<()> {
    if self.state.windows().len() == MAX_WINDOWS {
      return Ok(());
    }

    let title = char::from(b'A' + self.opened % 26).to_string();
    self.opened += 1;
    let window: WindowContainer = if step.subject.is_multiple_of(8) {
      NonTilingWindow::mock()
        .title(title)
        .state(WindowState::Floating(FloatingStateConfig::default()))
        .call()
        .into()
    } else {
      TilingWindow::mock()
        .title(title)
        .gaps_config(mock_inner_gaps())
        .call()
        .into()
    };
    let joins_stack = step.detail.is_multiple_of(4);
    let is_before = step.detail.is_multiple_of(2);

    self.act(&format!("open {}", describe(&window)), |world| {
      let insertion = match layout::insertion_target(
        &window.state(),
        joins_stack,
        &world.state,
      )? {
        // Goes by the real cursor otherwise.
        Insertion::Split {
          target, direction, ..
        } => Insertion::Split {
          target,
          direction,
          is_before,
        },
        insertion @ Insertion::At { .. } => insertion,
      };
      let other_tab = insertion
        .stack()
        .and_then(|stack| stack.windows().into_iter().next());

      layout::attach(&window.clone().into(), &insertion, &world.config)?;
      if let (WindowContainer::NonTilingWindow(window), Some(other_tab)) =
        (&window, other_tab)
      {
        match_stack_tabs(window, &other_tab);
      }
      set_focused_descendant(&window.clone().into(), None);

      let changed = if window.state() == WindowState::Tiling {
        window.parent().context("No parent.")?
      } else {
        window.into()
      };
      world
        .state
        .pending_sync
        .queue_container_to_redraw(changed)
        .queue_focus_change();
      Ok(())
    })
  }

  fn close(&mut self, step: Step) -> anyhow::Result<()> {
    let Some(window) = pick_from(&self.state.windows(), step.subject)
    else {
      return Ok(());
    };

    self.act(&format!("close {}", describe(&window)), |world| {
      unmanage_window(window, &mut world.state)
    })
  }

  /// Has the OS focus a window.
  fn focus(&mut self, step: Step) -> anyhow::Result<()> {
    let Some(window) = self.pick_shown_window(step.subject) else {
      return Ok(());
    };

    self.act(&format!("focus {}", describe(&window)), |world| {
      set_focused_descendant(&window.into(), None);
      world.state.pending_sync.queue_focused_effect_update();
      Ok(())
    })
  }

  /// Drags a tile with the mouse, and drops it somewhere or cancels that,
  /// or has the overview put it there.
  fn drag_window(&mut self, step: Step) -> anyhow::Result<()> {
    let Some(window) = self.pick_shown_tile(step.subject) else {
      return Ok(());
    };
    let monitor = pick_from(&self.state.monitors(), step.detail)
      .context("No monitor.")?;
    let bounds = monitor.native_properties().bounds;
    let point = Point {
      x: bounds.left + pixel(step.detail, MOCK_MONITOR_WIDTH),
      y: pixel(step.subject * 31, MOCK_MONITOR_HEIGHT),
    };
    let name = describe(&window);

    if step.subject.is_multiple_of(5) {
      let workspace =
        monitor.displayed_workspace().context("No workspace.")?;
      let name = format!("have the overview put {name} at {point:?}");
      return self.act(&name, |world| {
        place_tiling_window(
          &window,
          &workspace,
          &point,
          &mut world.state,
          &world.config,
        )
      });
    }

    self.act(&format!("press the mouse on {name}"), |world| {
      set_focused_descendant(&window.clone().into(), None);
      world.state.pending_sync.queue_focused_effect_update();
      Ok(())
    })?;

    let before = self.looks();
    // Sizes below the minimum, e.g. of the tabs of a stack that small,
    // aren't given back.
    let has_tiny_tile = window.workspace().is_some_and(|workspace| {
      workspace
        .descendants()
        .filter_map(|container| container.as_tiling_container().ok())
        .any(|container| container.tiling_size() < MIN_TILING_SIZE)
    });

    let id = window.id();
    let start = window.to_rect()?;
    let window = WindowContainer::from(window);
    window.set_active_drag(Some(ActiveDrag {
      operation: Some(ActiveDragOperation::Move),
      is_from_floating: false,
      initial_position: start.clone(),
    }));
    self.act(&format!("drag {name}"), |world| {
      float_for_drag(&window, false, &mut world.state, &world.config)
    })?;

    // Held by its center, or put back by the OS wherever the mouse is.
    let is_cancelled = step.subject % 5 == 1;
    let window = self.window(id)?;
    window.update_native_properties(|properties| {
      properties.frame = if is_cancelled {
        start
      } else {
        Rect::from_xy(
          point.x - start.width() / 2,
          point.y - start.height() / 2,
          start.width(),
          start.height(),
        )
      };
    });

    let (shown, _) = landing_rect(&window, &point, &self.state)?
      .context("The drop indicator shows nothing")?;
    let how = if is_cancelled { "cancel" } else { "drop it" };
    self.act(&format!("{how} at {point:?}"), |world| {
      handle_window_moved_or_resized_end(
        &window,
        Some(&point),
        &mut world.state,
        &world.config,
      )
    })?;

    let tile = match self.window(id)? {
      WindowContainer::TilingWindow(window) => tile_of(&window).into(),
      WindowContainer::NonTilingWindow(window) => dragged_tile(&window),
    };
    ensure!(
      !matches!(tile, Container::NonTilingWindow(_)),
      "A dropped window is left floating"
    );
    ensure!(
      is_near(&tile.to_rect()?, &shown),
      "A window landed elsewhere than the drop indicator showed"
    );

    let after = self.looks();
    ensure!(
      !is_cancelled
        || has_tiny_tile
        || before.iter().all(|(id, look)| {
          after.get(id).is_some_and(|after| after.is_like(look))
        }),
      "A cancelled drag changed the layout"
    );
    Ok(())
  }

  fn drag_edge(&mut self, step: Step) -> anyhow::Result<()> {
    let Some(window) = self.pick_shown_tile(step.subject) else {
      return Ok(());
    };

    let edges = ResizeEdges {
      left: step.detail.is_multiple_of(4),
      right: step.detail % 4 == 1,
      top: step.detail % 4 == 2,
      bottom: step.detail % 4 == 3,
    };
    let distance = pixel(step.detail / 4, 4000) - 2000;
    let delta = if edges.left || edges.right {
      (distance, 0)
    } else {
      (0, distance)
    };

    let name = format!("drag {edges:?} of {} by", describe(&window));
    self.act(&format!("{name} {delta:?}"), |world| {
      for container in drag_tiling_edges(&window, edges, delta)? {
        world
          .state
          .pending_sync
          .queue_container_to_redraw(container);
      }
      Ok(())
    })
  }

  fn plug_or_unplug_monitor(&mut self) -> anyhow::Result<()> {
    self.act("plug in or unplug the right monitor", |world| {
      let root = world.state.root_container.clone();

      if let Some(right) = world.right.take() {
        remove_monitor(right, &mut world.state, &world.config)?;
      } else {
        let right = mock_right_monitor(vec![]);
        attach_container(
          &right.clone().into(),
          &root.clone().into(),
          None,
        )?;
        move_bounded_workspaces_to_new_monitor(
          &right,
          &mut world.state,
          &world.config,
        )?;
        world.right = Some(right);
      }

      world.state.pending_sync.queue_container_to_redraw(root);
      Ok(())
    })
  }

  fn toggle_dynamic_workspaces(&mut self) -> anyhow::Result<()> {
    self.act("turn dynamic workspaces on or off", |world| {
      let general = &mut world.config.value.general;
      general.dynamic_workspaces = !general.dynamic_workspaces;
      Ok(())
    })
  }

  /// Runs a command, mostly on the focused container, as a keybinding
  /// does, or else on any window, as over IPC.
  fn command(&mut self, step: Step) -> anyhow::Result<()> {
    let text = COMMANDS[step.subject % COMMANDS.len()];
    let command: InvokeCommand = serde_json::from_value(text.into())?;

    let subject = if step.detail.is_multiple_of(5) {
      pick_from(&self.state.windows(), step.detail / 5)
        .map(Container::from)
    } else {
      None
    }
    .or_else(|| self.state.focused_container())
    .context("Nothing is focused")?;

    self.act(&format!("{text}, on {}", describe(&subject)), |world| {
      if command == InvokeCommand::ToggleMinimized {
        if let Ok(window) = subject.as_window_container() {
          return world.toggle_minimized(window);
        }
      }

      WindowManager::run_command(
        &command,
        subject,
        &mut world.state,
        &mut world.config,
      )
    })
  }

  /// Minimizes or restores `window`, which the WM's state only follows
  /// once the OS has done it.
  fn toggle_minimized(
    &mut self,
    window: WindowContainer,
  ) -> anyhow::Result<()> {
    let is_minimized = window.state() != WindowState::Minimized;
    window.update_native_properties(|properties| {
      properties.is_minimized = is_minimized;
    });

    let target_state = if is_minimized {
      WindowState::Minimized
    } else {
      window
        .prev_state()
        .unwrap_or(WindowState::default_from_config(&self.config.value))
    };
    let window = update_window_state(
      window,
      target_state,
      &mut self.state,
      &self.config,
    )?;

    if is_minimized {
      if let Some(target) = self.state.focus_target_after_removal(&window)
      {
        set_focused_descendant(&target, None);
        self.state.pending_sync.queue_focus_change();
      }
    }
    Ok(())
  }
}

fn pick_from<T: Clone>(items: &[T], pick: usize) -> Option<T> {
  items.get(pick.checked_rem(items.len())?).cloned()
}

fn pixel(pick: usize, length: i32) -> i32 {
  i32::try_from(pick).unwrap_or_default() % length
}

fn check_tree(state: &WmState) -> anyhow::Result<()> {
  let mut seen = HashSet::new();
  let mut unchecked: Vec<Container> =
    vec![state.root_container.clone().into()];

  while let Some(container) = unchecked.pop() {
    ensure!(
      seen.insert(container.id()),
      "A container is in the tree twice"
    );
    check_container(&container)?;
    unchecked.extend(container.children());
  }

  ensure!(state.focused_container().is_some(), "Nothing is focused");
  Ok(())
}

fn check_container(container: &Container) -> anyhow::Result<()> {
  let children = container.children();
  ensure!(
    children
      .iter()
      .all(|child| child.parent().as_ref() == Some(container)),
    "A child has another parent than its own"
  );

  let focus_order = container.borrow_child_focus_order().clone();
  ensure!(
    focus_order.len() == children.len()
      && children
        .iter()
        .all(|child| focus_order.contains(&child.id())),
    "A focus order doesn't match the children"
  );

  match container {
    Container::Monitor(_) => {
      ensure!(!children.is_empty(), "A monitor has no workspace");
    }
    Container::Split(split) => {
      ensure!(!children.is_empty(), "A split is empty");
      ensure!(
        children.iter().all(|c| c.as_tiling_container().is_ok()),
        "A split holds something that isn't tiling"
      );
      ensure!(
        split
          .parent()
          .and_then(|parent| parent.as_direction_container().ok())
          .is_some_and(|parent| {
            parent.tiling_direction() != split.tiling_direction()
          }),
        "A split runs the way its parent does"
      );
    }
    Container::Stack(stack) => {
      let windows = stack.windows();
      ensure!(!windows.is_empty(), "A stack is empty");
      ensure!(
        windows.len() == children.len()
          && windows
            .iter()
            .all(|w| w.state().is_same_state(&stack.state())),
        "A stack holds something else than windows in its state"
      );
      ensure!(
        stack.is_tiling()
          || stack.parent().is_some_and(|parent| parent.is_workspace()),
        "A stack that isn't tiling is in a split"
      );
    }
    Container::NonTilingWindow(window) => {
      ensure!(
        window.state() != WindowState::Tiling
          && window.parent().is_some_and(|parent| {
            parent.is_workspace() || parent.as_stack().is_some()
          }),
        "A window that isn't tiling is among the tiles"
      );
    }
    Container::Root(_)
    | Container::Workspace(_)
    | Container::TilingWindow(_) => {}
  }

  check_sizes(container)
}

fn check_sizes(container: &Container) -> anyhow::Result<()> {
  // Tabs all fill their stack.
  if container.as_direction_container().is_err() {
    return Ok(());
  }

  let tiles = container.tiling_children().collect::<Vec<_>>();
  let sizes = tiles
    .iter()
    .map(TilingSizeGetters::tiling_size)
    .collect::<Vec<_>>();

  ensure!(
    sizes.iter().all(|size| *size > 0. && *size < 1.01),
    "A tiling size is out of range"
  );

  // Columns have widths of their own.
  let is_strip = tiles
    .first()
    .is_none_or(|tile| column_workspace(tile).is_some());
  if !is_strip && (sizes.iter().sum::<f32>() - 1.).abs() > 0.01 {
    bail!("Tiling sizes don't add up to 1");
  }
  Ok(())
}

/// The tree in short notation: `*` marks displayed workspaces and `!` the
/// focused container, `|` runs left to right and `/` top to bottom.
fn describe_tree(state: &WmState) -> String {
  fn write(
    container: &Container,
    focused: Option<&Container>,
    out: &mut String,
  ) {
    out.push_str(&describe(container));
    if focused == Some(container) {
      out.push('!');
    }
    if let Ok(tile) = container.as_tiling_container() {
      let _ = write!(out, ":{:.2}", tile.tiling_size());
    }

    let separator = match container.as_direction_container() {
      Ok(parent)
        if parent.tiling_direction() == TilingDirection::Vertical =>
      {
        " / "
      }
      _ => " | ",
    };
    for (index, child) in container.children().iter().enumerate() {
      out.push_str(if index == 0 { "[" } else { separator });
      write(child, focused, out);
    }
    if container.has_children() {
      out.push(']');
    }
  }

  let mut out = String::new();
  let focused = state.focused_container();
  write(
    &state.root_container.clone().into(),
    focused.as_ref(),
    &mut out,
  );
  out
}

fn describe(container: &impl CommonGetters) -> String {
  match container.as_container() {
    Container::Root(_) => String::new(),
    Container::Monitor(_) => "monitor".to_string(),
    Container::Workspace(workspace) => format!(
      "{} {}{}",
      match workspace.layout() {
        Layout::Scrolling => "strip",
        _ => "workspace",
      },
      workspace.config().name,
      if workspace.is_displayed() { "*" } else { "" },
    ),
    Container::Split(_) => "split".to_string(),
    Container::Stack(_) => "stack".to_string(),
    Container::TilingWindow(window) => window.native_properties().title,
    Container::NonTilingWindow(window) => format!(
      "{} ({})",
      window.native_properties().title,
      match window.state() {
        WindowState::Floating(_) => "floating",
        WindowState::Fullscreen(_) => "fullscreen",
        WindowState::Minimized => "minimized",
        WindowState::Tiling => "tiling",
      }
    ),
  }
}
