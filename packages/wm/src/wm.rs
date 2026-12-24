use std::{
  collections::HashMap,
  time::{Duration, Instant},
};

use anyhow::{bail, Context};
use tokio::sync::mpsc::{self};
use tracing::warn;
use uuid::Uuid;
use wm_common::{
  FloatingStateConfig, FullscreenStateConfig, InvokeCommand,
  TitleBarVisibility, WindowState, WmEvent,
};
use wm_platform::{
  Dispatcher, GrabEvent, GrabListener, GuardedClick, Keybinding,
  KeybindingEvent, LengthValue, OverviewAction, PlatformEvent, RectDelta,
  WindowEvent,
};

use crate::{
  commands::{
    column::{
      center_column, center_visible_columns, consume_or_expel_window,
      consume_window_into_column, cycle_column_width, cycle_window_height,
      expand_column_to_available_width, expel_window_from_column,
      focus_column, focus_window_in_column, maximize_column, move_column,
      reset_window_height, set_column_display, swap_window, ColumnTarget,
      RowTarget,
    },
    container::{
      focus_container_by_id, focus_in_direction, set_focused_descendant,
      set_tiling_direction, toggle_tiling_direction,
    },
    general::{
      cycle_focus, disable_binding_mode, enable_binding_mode,
      platform_sync, reload_config, shell_exec, toggle_pause,
    },
    monitor::focus_monitor,
    window::{
      close_duplicate_tabs, close_window, cycle_stack_focus,
      float_out_of_stack, focus_stack_index, focus_urgent_window,
      ignore_window, move_stack_tab, move_to_stack,
      move_window_in_direction, move_window_to_workspace, resize_window,
      set_window_position, set_window_size, set_window_urgency,
      stack_absorb_neighbor, stack_all, toggle_stack, unstack_all,
      update_window_state, WindowPositionTarget,
    },
    workspace::{
      focus_special_workspace, focus_workspace,
      move_window_to_special_workspace, move_workspace_in_direction,
      set_layout, update_workspace_config,
    },
  },
  error_notifier::keep_first_error,
  events::{
    handle_display_settings_changed, handle_mouse_move,
    handle_window_attention_requested, handle_window_destroyed,
    handle_window_focused, handle_window_hidden,
    handle_window_minimize_ended, handle_window_minimized,
    handle_window_moved_or_resized, handle_window_reparented,
    handle_window_shown, handle_window_title_changed,
    handle_z_order_changed,
  },
  ipc_server::IpcServer,
  models::{workspace_target, Container},
  overview::KeyRoute,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub struct WindowManager {
  pub event_rx: mpsc::UnboundedReceiver<WmEvent>,
  pub exit_rx: mpsc::UnboundedReceiver<()>,
  pub animation_tick_rx: mpsc::UnboundedReceiver<()>,
  /// Actions taken in the overview, with their session. Never yields on
  /// platforms without the overview.
  pub overview_action_rx: mpsc::UnboundedReceiver<(u64, OverviewAction)>,
  pub state: WmState,
  /// Actions taken in tab bars, keyed by stack ID. Never yields on
  /// platforms without tab bars.
  pub tab_action_rx:
    mpsc::UnboundedReceiver<(uuid::Uuid, wm_platform::TabAction)>,
  /// Clicks the `ClickGuard` kept from where they landed.
  pub guarded_click_rx: mpsc::UnboundedReceiver<GuardedClick>,
  /// Set while `GLAZEWM_FLICKER_LOG` is.
  pub flicker_log: Option<crate::flicker_log::FlickerLog>,
}

impl WindowManager {
  pub fn new(
    config: &mut UserConfig,
    dispatcher: Dispatcher,
  ) -> anyhow::Result<Self> {
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let (exit_tx, exit_rx) = mpsc::unbounded_channel();
    let (animation_tick_tx, animation_tick_rx) = mpsc::unbounded_channel();
    let (overview_action_tx, overview_action_rx) =
      mpsc::unbounded_channel();
    let (tab_action_tx, tab_action_rx) = mpsc::unbounded_channel();
    let (guarded_click_tx, guarded_click_rx) = mpsc::unbounded_channel();

    let mut state = WmState::new(
      dispatcher,
      event_tx,
      exit_tx,
      animation_tick_tx,
      overview_action_tx,
      tab_action_tx,
      guarded_click_tx,
    );
    state.populate(config)?;

    // Start animation timer if `populate` created any animations. This
    // mirrors the `ensure_timer_running` call at the end of
    // `process_event` for the initial population path.
    state.animation_manager.ensure_timer_running();

    Ok(Self {
      event_rx,
      exit_rx,
      animation_tick_rx,
      overview_action_rx,
      state,
      tab_action_rx,
      guarded_click_rx,
      flicker_log: crate::flicker_log::FlickerLog::new(),
    })
  }

  /// Focuses the window a click the `ClickGuard` kept was on: a guarded
  /// window, which scrolls it into view, or one drawn moving.
  pub fn process_guarded_click(
    &mut self,
    click: &GuardedClick,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    let state = &mut self.state;

    if state.is_paused || state.overview.is_shown() {
      return Ok(());
    }

    match click {
      GuardedClick::Window(window) => {
        let Some(window) = state.window_from_native(window) else {
          return Ok(());
        };

        set_focused_descendant(&window.as_container(), None);
        state.pending_sync.queue_focus_change();
      }
      GuardedClick::Motion(point) => {
        crate::animation::motion_clicks::focus_moving_window_at(
          point, state,
        );
      }
    }

    self.sync_pending(config)
  }

  /// Handles an event of the grab gestures `listener` reports.
  pub fn process_grab_event(
    &mut self,
    event: GrabEvent,
    listener: &GrabListener,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    if let Some(flicker_log) = &mut self.flicker_log {
      flicker_log.note("grab".to_string(), Instant::now());
    }

    let result = crate::grab::handle_grab_event(
      event,
      listener,
      &mut self.state,
      config,
    );
    self.sync_after(result, config)
  }

  /// Hands `listener` the windows it may grab, ending a gesture whose
  /// window can no longer take it.
  pub fn sync_grab(
    &mut self,
    listener: &GrabListener,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    let result =
      crate::grab::sync_listener(listener, &mut self.state, config);
    self.sync_after(result, config)
  }

  /// Syncs what changed, after an error too: that can follow a change to
  /// the layout.
  fn sync_after(
    &mut self,
    mut result: anyhow::Result<()>,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    keep_first_error(&mut result, self.sync_pending(config));
    result
  }

  fn sync_pending(&mut self, config: &UserConfig) -> anyhow::Result<()> {
    let state = &mut self.state;

    if !state.is_paused && state.pending_sync.has_changes() {
      platform_sync(state, config)?;
    }

    state.animation_manager.ensure_timer_running();
    Ok(())
  }

  /// Opens the overview once the cursor has rested in the hot corner.
  pub fn process_hot_corner(
    &mut self,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    let result =
      crate::overview::process_hot_corner(&mut self.state, config);
    self.sync_after(result, config)
  }

  /// Unmanages windows that are gone without an event having said so.
  pub fn cleanup_invalid_windows(
    &mut self,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    if self.state.is_paused {
      return Ok(());
    }

    let result = self.state.cleanup_invalid_windows();
    self.sync_after(result, config)
  }

  /// Carries out an action taken in the tab bar of stack `stack_id`.
  pub fn process_tab_action(
    &mut self,
    stack_id: Uuid,
    action: wm_platform::TabAction,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    use wm_common::VecDequeExt;
    use wm_platform::TabAction;

    use crate::models::StackContainer;

    if let Some(flicker_log) = &mut self.flicker_log {
      flicker_log.note(format!("tab bar {action:?}"), Instant::now());
    }

    let Some(stack) = self.state.container_by_id(stack_id) else {
      return Ok(());
    };

    let tab = |index| {
      stack
        .as_stack()
        .and_then(|stack| stack.windows().into_iter().nth(index))
    };

    let (command, subject) = match action {
      TabAction::Activate(index) => (
        InvokeCommand::FocusStackIndex { index },
        Some(stack.clone()),
      ),
      TabAction::Close(index) => {
        (InvokeCommand::Close, tab(index).map(Into::into))
      }
      TabAction::Detach(index) => {
        (InvokeCommand::ToggleStack, tab(index).map(Into::into))
      }
      TabAction::Float(index) => {
        let Some(window) = tab(index) else {
          return Ok(());
        };

        let state = &mut self.state;
        float_out_of_stack(&window, state, config)?;
        if !state.is_paused {
          platform_sync(state, config)?;
        }

        return Ok(());
      }
      TabAction::Cycle { prev } => (
        InvokeCommand::CycleStackFocus { prev },
        stack.as_stack().and_then(StackContainer::active_child),
      ),
      TabAction::Move { from, to } => {
        let Some(moved) = tab(from) else {
          return Ok(());
        };
        let moved: Container = moved.into();

        stack.borrow_children_mut().shift_to_index(to, moved);

        let state = &mut self.state;
        state.pending_sync.queue_container_to_redraw(stack);
        if !state.is_paused {
          platform_sync(state, config)?;
        }

        return Ok(());
      }
    };

    let Some(subject) = subject else {
      return Ok(());
    };

    self
      .process_commands(&vec![command], Some(subject.id()), config)
      .map(|_| ())
  }

  /// Presses the `send_keys_on_join` keys that are due.
  pub fn process_auto_stack_keys(
    &mut self,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    let state = &mut self.state;

    send_due_keys(state);

    if !state.is_paused && state.pending_sync.has_changes() {
      platform_sync(state, config)?;
    }

    self.state.animation_manager.ensure_timer_running();

    Ok(())
  }

  /// When [`process_closing_windows`](Self::process_closing_windows) is
  /// next due.
  pub fn next_closing_check(&self) -> Option<std::time::Instant> {
    self.state.closing_windows.next_check()
  }

  /// Follows up on windows closed behind a close animation: forgets the
  /// closed ones, and puts back the ones whose app kept them open.
  pub fn process_closing_windows(
    &mut self,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    use wm_platform::NativeWindow;

    use crate::{
      closing_windows::{CloseOutcome, ClosingAction, WindowProbe},
      commands::window::manage_window,
    };

    let state = &mut self.state;

    let actions =
      state
        .closing_windows
        .poll(std::time::Instant::now(), |handle| {
          let native = NativeWindow::from_handle(handle);
          WindowProbe {
            is_alive: native.is_valid(),
            is_shown: native.has_window_style(wm_platform::WS_VISIBLE),
            has_modal_prompt: native.has_modal_prompt(),
          }
        });

    for action in actions {
      match action {
        ClosingAction::SendClose { id, handle } => {
          tracing::warn!(
            "Close animation of {id} did not finish; closing it now."
          );

          // Dropped so that a late finish can't close the window again
          // after it has been put back.
          state.animation_manager.remove_animation(&id);
          state.window_overlays.remove(&id);

          tracing::debug!("Sending WM_CLOSE to {id}, still cloaked.");
          if let Err(err) = NativeWindow::from_handle(handle).close() {
            warn!("Failed to close window: {:?}", err);
          }
        }
        ClosingAction::Resolved {
          id,
          handle,
          outcome,
        } => {
          let native = NativeWindow::from_handle(handle);

          if outcome == CloseOutcome::Closed {
            // Gone while its close animation still plays, e.g. closed by
            // its app or crashed: the stand-in has nothing left to draw,
            // so its ring and backdrop would play on around nothing.
            if state.animation_manager.has_close_animation(&id) {
              state.animation_manager.remove_animation(&id);
              state.window_overlays.remove(&id);
            }
            continue;
          }

          // Managed again in the meantime, so its cloak is the WM's to
          // decide as for any other window.
          if state.window_from_native(&native).is_some() {
            continue;
          }

          // Uncloaked even when hidden by the app (e.g. to its tray
          // icon), so it doesn't come back invisible when shown again.
          tracing::debug!("Uncloaking closing window {id}: {outcome:?}.");
          let _ = native.set_cloaked(false);

          if outcome == CloseOutcome::Refused {
            tracing::info!(
              "Window {id} stayed open after being closed; managing it \
               again."
            );

            // Logged rather than returned, so the remaining windows are
            // still handled.
            if let Err(err) = manage_window(native, None, state, config) {
              warn!("Failed to manage window {id} again: {err:?}");
            }
          }
        }
      }
    }

    if !state.is_paused && state.pending_sync.has_changes() {
      platform_sync(state, config)?;
    }

    self.state.animation_manager.ensure_timer_running();

    Ok(())
  }

  /// Runs the commands of the keybinding pressed, unless it is cooling
  /// down. While the overview is open, it acts on what is picked there,
  /// or on the overview itself (see `route_keybinding`).
  fn process_keybinding(
    &mut self,
    event: &KeybindingEvent,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    let commands = config
      .active_keybinding_configs(
        &self.state.binding_modes,
        self.state.is_paused,
      )
      .find(|kb_config| kb_config.bindings.contains(&event.keybinding))
      .filter(|kb_config| {
        is_off_cooldown(
          &mut self.state.keybinding_cooldowns,
          &event.keybinding,
          kb_config.cooldown_ms,
          event.time,
        )
      })
      .map(|kb_config| kb_config.commands.clone());

    let Some(commands) = commands else {
      return Ok(());
    };

    if self.state.overview.is_open() {
      match crate::overview::route_keybinding(&commands) {
        KeyRoute::Wm => {}
        KeyRoute::WmOnPick => {
          self.focus_overview_pick(config)?;
          self.process_commands(&commands, None, config)?;
          self.state.overview.follow_focus();
          return Ok(());
        }
        KeyRoute::Dropped => return Ok(()),
        KeyRoute::Overview(input) => {
          // One that took no input was closed by that; the WM runs the
          // keybinding then.
          if self.state.overview.input(input) {
            return Ok(());
          }
        }
      }
    }

    self.process_commands(&commands, None, config).map(|_| ())
  }

  pub fn process_event(
    &mut self,
    event: PlatformEvent,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    if let Some(flicker_log) = &mut self.flicker_log {
      flicker_log.note_event(&event);
    }

    let result = self.handle_event(event, config);
    self.sync_after(result, config)
  }

  fn handle_event(
    &mut self,
    event: PlatformEvent,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    let state = &mut self.state;

    match event {
      PlatformEvent::DisplaySettingsChanged => {
        handle_display_settings_changed(state, config)
      }
      PlatformEvent::Keybinding(keybinding_event) => {
        self.process_keybinding(&keybinding_event, config)
      }
      PlatformEvent::Mouse(event) => {
        crate::overview::check_hot_corner(&event, state, config)?;
        handle_mouse_move(&event, state, config)
      }
      PlatformEvent::Window(window_event) => match window_event {
        WindowEvent::Focused { window, .. } => {
          crate::grab::note_focused(state, &window);
          handle_window_focused(&window, state, config)?;
          crate::stay_interactive::keep_stacked_windows_interactive(
            &window, state, config,
          )?;
          Ok(())
        }
        WindowEvent::Shown {
          window,
          notification,
        } => {
          let shown = window.clone();
          let hidden_tab = self
            .flicker_log
            .as_ref()
            .and_then(|_| crate::flicker_log::hidden_tab(state, &window))
            .map(|tab| {
              let sighting = crate::flicker_log::HiddenTabSighting::take(
                &tab,
                notification.occurred_at(),
              );
              (tab, sighting)
            });
          let handling_start = Instant::now();

          handle_window_shown(window, state, config)?;

          if let (Some(flicker_log), Some((tab, sighting))) =
            (&mut self.flicker_log, hidden_tab)
          {
            flicker_log.note_hidden_tab_shown(
              &tab,
              &sighting,
              handling_start.elapsed(),
            );
          }
          crate::stay_interactive::keep_stacked_windows_interactive(
            &shown, state, config,
          )?;
          Ok(())
        }
        WindowEvent::Hidden { window, .. } => {
          handle_window_hidden(&window, state)
        }
        WindowEvent::MovedOrResized {
          window,
          is_interactive_start,
          is_interactive_end,
          ..
        } => handle_window_moved_or_resized(
          &window,
          is_interactive_start,
          is_interactive_end,
          state,
          config,
        ),
        WindowEvent::Minimized { window, .. } => {
          handle_window_minimized(&window, state, config)
        }
        WindowEvent::MinimizeEnded { window, .. } => {
          handle_window_minimize_ended(&window, state, config)
        }
        WindowEvent::TitleChanged { window, .. } => {
          handle_window_title_changed(&window, state, config)
        }
        WindowEvent::AttentionRequested { window, .. } => {
          handle_window_attention_requested(&window, state)
        }
        WindowEvent::Reparented { window, .. } => {
          handle_window_reparented(window, state, config)
        }
        WindowEvent::ZOrderChanged { .. } => {
          handle_z_order_changed(state);
          Ok(())
        }
        WindowEvent::Destroyed { window_id, .. } => {
          handle_window_destroyed(window_id, state)
        }
      },
    }
  }

  /// Runs an animation frame in place of a timer thread that stopped
  /// ticking, and replaces that thread.
  pub fn recover_stalled_animations(
    &mut self,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    self.state.animation_manager.replace_stalled_timer();
    self.update_animations(config)
  }

  /// Makes ready peeks of tiles at rest while the WM is idle (see
  /// `peek_view::prewarm_ready`).
  pub fn prewarm_peeks(&mut self, config: &UserConfig) {
    crate::animation::peek_view::prewarm_ready(&mut self.state, config);
  }

  /// Updates all active animations and redraws windows that are animating.
  pub fn update_animations(
    &mut self,
    config: &UserConfig,
  ) -> anyhow::Result<()> {
    use crate::animation::AnimationManager;
    // Before the frame, which may hand back a window whose owned windows,
    // e.g. a stack's hidden tabs, the shell then uncloaks with it.
    crate::commands::general::keep_hidden_tabs_behind(&self.state);
    // Access animation_manager through state to avoid double borrow
    let result =
      AnimationManager::update_internal(&mut self.state, config);
    crate::animation::motion_clicks::sync_motion_guard(&mut self.state);
    // A frame can hand a window back, uncloaking it, outside a sync.
    crate::commands::general::recloak_owned_windows(&self.state);
    crate::commands::general::keep_windows_below_companions(&self.state);
    result
  }

  pub fn process_commands(
    &mut self,
    commands: &Vec<InvokeCommand>,
    subject_container_id: Option<Uuid>,
    config: &mut UserConfig,
  ) -> anyhow::Result<Uuid> {
    if let Some(flicker_log) = &mut self.flicker_log {
      flicker_log.note_commands(commands);
    }

    let state = &mut self.state;

    // Get the container to run WM commands with.
    let subject_container = match subject_container_id {
      Some(id) => state.container_by_id(id).with_context(|| {
        format!("No container found with the given ID '{id}'.")
      })?,
      None => state
        .focused_container()
        .context("No subject container for command.")?,
    };

    let mut result = WindowManager::run_commands(
      commands,
      subject_container,
      state,
      config,
    );

    // After an error too: the commands before the failed one still count.
    if state.pending_sync.has_changes() {
      keep_first_error(&mut result, platform_sync(state, config));
    }

    // Start animation timer if animations were created by a command (e.g.
    // startup commands or IPC commands). Without this, surrogate
    // animations started outside of the platform event loop would
    // never tick, leaving windows permanently cloaked.
    self.state.animation_manager.ensure_timer_running();

    result
  }

  pub fn run_commands(
    commands: &Vec<InvokeCommand>,
    subject_container: Container,
    state: &mut WmState,
    config: &mut UserConfig,
  ) -> anyhow::Result<Uuid> {
    let mut current_subject_container = subject_container;

    for command in commands {
      WindowManager::run_command(
        command,
        current_subject_container.clone(),
        state,
        config,
      )?;

      // Update the subject container in case the container type changes.
      // For example, when going from a tiling to a floating window.
      current_subject_container =
        if current_subject_container.is_detached() {
          match state.container_by_id(current_subject_container.id()) {
            Some(container) => container,
            None => break,
          }
        } else {
          current_subject_container
        }
    }

    Ok(current_subject_container.id())
  }

  #[allow(clippy::too_many_lines)]
  pub fn run_command(
    command: &InvokeCommand,
    subject_container: Container,
    state: &mut WmState,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    // No-op if WM is currently paused.
    if state.is_paused && *command != InvokeCommand::WmTogglePause {
      return Ok(());
    }

    if subject_container.is_detached() {
      bail!("Cannot run command because subject container is detached.");
    }

    crate::particles::note_command(state, &subject_container, command);

    match &command {
      InvokeCommand::AdjustBorders(args) => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        let args = args.clone();
        let border_delta = RectDelta::new(
          args.left.unwrap_or(LengthValue::from_px(0)),
          args.top.unwrap_or(LengthValue::from_px(0)),
          args.right.unwrap_or(LengthValue::from_px(0)),
          args.bottom.unwrap_or(LengthValue::from_px(0)),
        );

        window.set_border_delta(border_delta);
        state.pending_sync.queue_container_to_redraw(window);

        Ok(())
      }
      InvokeCommand::Close => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        close_window(&window, state, config)
      }
      InvokeCommand::Focus(args) => {
        if let Some(direction) = &args.direction {
          focus_in_direction(&subject_container, direction, state)?;
        }

        if let Some(target) = workspace_target!(&args) {
          focus_workspace(target, state, config)?;
        }

        if let Some(container_id) = &args.container_id {
          focus_container_by_id(container_id, state, config)?;
        }

        if let Some(monitor_index) = &args.monitor {
          focus_monitor(*monitor_index, state, config)?;
        }

        if args.urgent_window {
          focus_urgent_window(state, config)?;
        }

        if args.special_workspace {
          focus_special_workspace(state, config)?;
        }

        let column_target = if args.first_column {
          Some(ColumnTarget::First)
        } else if args.last_column {
          Some(ColumnTarget::Last)
        } else if args.next_column {
          Some(ColumnTarget::Next)
        } else if args.prev_column {
          Some(ColumnTarget::Previous)
        } else {
          args.column.map(ColumnTarget::Index)
        };

        if let Some(target) = column_target {
          focus_column(&subject_container, target, state);
        }

        let row_target = if args.column_top {
          Some(RowTarget::Top)
        } else if args.column_bottom {
          Some(RowTarget::Bottom)
        } else {
          args.window_in_column.map(RowTarget::Index)
        };

        if let Some(target) = row_target {
          focus_window_in_column(&subject_container, target, state);
        }

        Ok(())
      }
      // No-op at runtime. `force-manage` is a marker that is evaluated
      // before a window is managed (see `check_is_manageable`).
      InvokeCommand::ForceManage => Ok(()),
      InvokeCommand::Ignore => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        ignore_window(window, state)
      }
      InvokeCommand::Move(args) => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        if let Some(direction) = &args.direction {
          move_window_in_direction(
            window.clone(),
            direction,
            state,
            config,
          )?;
        }

        if let Some(target) = workspace_target!(&args) {
          move_window_to_workspace(window.clone(), target, state, config)?;
        }

        if args.special_workspace {
          move_window_to_special_workspace(window.clone(), state, config)?;
        }

        let column_target = if args.first_column {
          Some(ColumnTarget::First)
        } else if args.last_column {
          Some(ColumnTarget::Last)
        } else {
          args.column.map(ColumnTarget::Index)
        };

        if let Some(target) = column_target {
          move_column(&window.into(), target, state)?;
        }

        Ok(())
      }
      InvokeCommand::MoveWorkspace { direction } => {
        let workspace =
          subject_container.workspace().context("No workspace.")?;

        move_workspace_in_direction(&workspace, direction, state, config)
      }
      InvokeCommand::Position(args) => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        if args.centered {
          set_window_position(
            window,
            &WindowPositionTarget::Centered,
            state,
          )
        } else {
          set_window_position(
            window,
            &WindowPositionTarget::Coordinates(args.x_pos, args.y_pos),
            state,
          )
        }
      }
      InvokeCommand::UpdateWorkspaceConfig {
        workspace,
        new_config,
      } => {
        let workspace = if let Some(workspace_name) = workspace {
          state
            .workspace_by_name(workspace_name)
            .context("Workspace doesn't exist.")?
        } else {
          subject_container.workspace().context("No workspace.")?
        };
        update_workspace_config(&workspace, state, config, new_config)
      }
      InvokeCommand::Resize(args) => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        resize_window(
          &window,
          args.width.clone(),
          args.height.clone(),
          state,
        )
      }
      InvokeCommand::SetFloating {
        centered,
        shown_on_top,
        x_pos,
        y_pos,
        width,
        height,
      } => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        let floating_defaults =
          &config.value.window_behavior.state_defaults.floating;
        let centered = centered.unwrap_or(floating_defaults.centered);

        let window = update_window_state(
          window.clone(),
          WindowState::Floating(FloatingStateConfig {
            centered,
            shown_on_top: shown_on_top
              .unwrap_or(floating_defaults.shown_on_top),
          }),
          state,
          config,
        )?;

        // Allow size and position to be set if window has not previously
        // been manually placed.
        if !window.has_custom_floating_placement() {
          if width.is_some() || height.is_some() {
            set_window_size(
              window.clone(),
              width.clone(),
              height.clone(),
              state,
            )?;
          }

          if centered {
            set_window_position(
              window,
              &WindowPositionTarget::Centered,
              state,
            )?;
          } else if x_pos.is_some() || y_pos.is_some() {
            set_window_position(
              window,
              &WindowPositionTarget::Coordinates(*x_pos, *y_pos),
              state,
            )?;
          }
        }

        Ok(())
      }
      InvokeCommand::SetFullscreen {
        maximized,
        shown_on_top,
      } => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        let fullscreen_defaults =
          &config.value.window_behavior.state_defaults.fullscreen;

        let window = update_window_state(
          window.clone(),
          WindowState::Fullscreen(FullscreenStateConfig {
            maximized: maximized.unwrap_or(fullscreen_defaults.maximized),
            shown_on_top: shown_on_top
              .unwrap_or(fullscreen_defaults.shown_on_top),
          }),
          state,
          config,
        )?;

        // WM-initiated, so this transition is allowed to animate (see
        // `PendingSync::wm_fullscreen_toggles`).
        state.pending_sync.mark_wm_fullscreen_toggle(window.id());

        Ok(())
      }
      InvokeCommand::SetMinimized => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        update_window_state(
          window.clone(),
          WindowState::Minimized,
          state,
          config,
        )?;

        Ok(())
      }
      InvokeCommand::SetTiling => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        update_window_state(window, WindowState::Tiling, state, config)?;

        Ok(())
      }
      InvokeCommand::SetUrgency { urgent } => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        set_window_urgency(&window, urgent.unwrap_or(true), state)?;

        Ok(())
      }
      InvokeCommand::SetTitleBarVisibility { visibility } => {
        if let Ok(window) = subject_container.as_window_container() {
          _ = window.native().set_title_bar_visibility(
            *visibility == TitleBarVisibility::Shown,
          );
        }

        Ok(())
      }
      InvokeCommand::SetTransparency(args) => {
        if let Ok(window) = subject_container.as_window_container() {
          if let Some(opacity) = &args.opacity {
            _ = window.native().set_transparency(opacity);
          }

          if let Some(opacity_delta) = &args.opacity_delta {
            _ = window.native().adjust_transparency(opacity_delta);
          }
        }

        Ok(())
      }
      InvokeCommand::ShellExec {
        hide_window,
        command,
      } => shell_exec(&command.join(" "), *hide_window, state),
      InvokeCommand::Size(args) => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        set_window_size(
          window,
          args.width.clone(),
          args.height.clone(),
          state,
        )
      }
      InvokeCommand::ToggleFloating {
        centered,
        shown_on_top,
      } => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        let floating_defaults =
          &config.value.window_behavior.state_defaults.floating;

        let centered = centered.unwrap_or(floating_defaults.centered);
        let target_state = WindowState::Floating(FloatingStateConfig {
          centered,
          shown_on_top: shown_on_top
            .unwrap_or(floating_defaults.shown_on_top),
        });

        let window = update_window_state(
          window.clone(),
          window.toggled_state(target_state, config),
          state,
          config,
        )?;

        if !window.has_custom_floating_placement() && centered {
          set_window_position(
            window,
            &WindowPositionTarget::Centered,
            state,
          )?;
        }

        Ok(())
      }
      InvokeCommand::ToggleFullscreen {
        maximized,
        shown_on_top,
      } => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        let fullscreen_defaults =
          &config.value.window_behavior.state_defaults.fullscreen;

        let target_state =
          WindowState::Fullscreen(FullscreenStateConfig {
            maximized: maximized.unwrap_or(fullscreen_defaults.maximized),
            shown_on_top: shown_on_top
              .unwrap_or(fullscreen_defaults.shown_on_top),
          });

        let window = update_window_state(
          window.clone(),
          window.toggled_state(target_state, config),
          state,
          config,
        )?;

        // WM-initiated, so this transition is allowed to animate (see
        // `PendingSync::wm_fullscreen_toggles`).
        state.pending_sync.mark_wm_fullscreen_toggle(window.id());

        Ok(())
      }
      InvokeCommand::ToggleMinimized => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        update_window_state(
          window.clone(),
          window.toggled_state(WindowState::Minimized, config),
          state,
          config,
        )?;

        Ok(())
      }
      InvokeCommand::ToggleOverview { preset, layout } => {
        if let Some(layout) = layout {
          tracing::warn!(
            "Ignoring `--layout {layout}`: the overview's named layouts \
             are gone; use `--preset`."
          );
        }
        crate::overview::toggle_overview(
          state,
          config,
          preset.as_deref(),
        )?;

        Ok(())
      }
      InvokeCommand::ToggleTiling => {
        let Ok(window) = subject_container.as_window_container() else {
          return Ok(());
        };

        update_window_state(
          window.clone(),
          window.toggled_state(WindowState::Tiling, config),
          state,
          config,
        )?;

        Ok(())
      }
      InvokeCommand::ToggleStack => {
        if let Ok(window) = subject_container.as_window_container() {
          toggle_stack(&window, state, config)?;
          state.pending_sync.queue_focus_change();
        }
        Ok(())
      }
      InvokeCommand::CycleStackFocus { prev } => {
        cycle_stack_focus(&subject_container, *prev, state);
        state.pending_sync.queue_focus_change();
        Ok(())
      }
      InvokeCommand::FocusStackIndex { index } => {
        focus_stack_index(&subject_container, *index, state);
        state.pending_sync.queue_focus_change();
        Ok(())
      }
      InvokeCommand::StackAbsorbNeighbor { direction } => {
        if let Some(window) = subject_container.as_tiling_window().cloned()
        {
          stack_absorb_neighbor(&window, direction, state, config)?;
          state.pending_sync.queue_focus_change();
        }
        Ok(())
      }
      InvokeCommand::MoveToStack { name } => {
        if let Ok(window) = subject_container.as_window_container() {
          let window = move_to_stack(window, name, state, config)?;

          // Only re-assert focus for the focused window, so a rule run on
          // a background window doesn't steal focus.
          if window.has_focus(None) {
            state.pending_sync.queue_focus_change();
          }
        }
        Ok(())
      }
      InvokeCommand::StackAll => {
        if let Some(workspace) = subject_container.workspace() {
          stack_all(&workspace, state, config)?;
          state.pending_sync.queue_focus_change();
        }
        Ok(())
      }
      InvokeCommand::UnstackAll => {
        if let Some(workspace) = subject_container.workspace() {
          unstack_all(&workspace, state)?;
          state.pending_sync.queue_focus_change();
        }
        Ok(())
      }
      InvokeCommand::MoveStackTab { prev } => {
        move_stack_tab(&subject_container, *prev, state);
        Ok(())
      }
      InvokeCommand::FloatOutOfStack => {
        if let Ok(window) = subject_container.as_window_container() {
          float_out_of_stack(&window, state, config)?;
        }
        Ok(())
      }
      InvokeCommand::StayInteractive => {
        if let Ok(window) = subject_container.as_window_container() {
          state.stay_interactive.mark(window.native().id());
        }
        Ok(())
      }
      InvokeCommand::ToggleTilingDirection => {
        toggle_tiling_direction(subject_container, state, config)
      }
      InvokeCommand::SetTilingDirection { tiling_direction } => {
        set_tiling_direction(
          subject_container,
          state,
          config,
          tiling_direction,
        )
      }
      InvokeCommand::SetLayout { layout } => {
        let workspace =
          subject_container.workspace().context("No workspace.")?;
        set_layout(&workspace, *layout, state)
      }
      InvokeCommand::CycleColumnWidth { back } => {
        cycle_column_width(&subject_container, !back, state, config)
      }
      InvokeCommand::CycleWindowHeight { back } => {
        cycle_window_height(&subject_container, !back, state, config)
      }
      InvokeCommand::ResetWindowHeight => {
        reset_window_height(&subject_container, state);
        Ok(())
      }
      InvokeCommand::MaximizeColumn => {
        maximize_column(&subject_container, state);
        Ok(())
      }
      InvokeCommand::ExpandColumnToAvailableWidth => {
        expand_column_to_available_width(&subject_container, state)
      }
      InvokeCommand::CenterColumn => {
        center_column(&subject_container, state);
        Ok(())
      }
      InvokeCommand::CenterVisibleColumns => {
        center_visible_columns(&subject_container, state)
      }
      InvokeCommand::ConsumeOrExpelWindow { direction } => {
        consume_or_expel_window(
          &subject_container,
          direction,
          state,
          config,
        )
      }
      InvokeCommand::ConsumeWindowIntoColumn => {
        consume_window_into_column(&subject_container, state, config)
      }
      InvokeCommand::ExpelWindowFromColumn => {
        expel_window_from_column(&subject_container, state)
      }
      InvokeCommand::SwapWindow { direction } => {
        swap_window(&subject_container, direction, state)
      }
      InvokeCommand::ToggleColumnTabbedDisplay => {
        set_column_display(&subject_container, None, state, config)
      }
      InvokeCommand::SetColumnDisplay { display } => set_column_display(
        &subject_container,
        Some(*display),
        state,
        config,
      ),
      InvokeCommand::WmCycleFocus {
        omit_floating,
        omit_fullscreen,
        omit_minimized,
        omit_tiling,
      } => cycle_focus(
        *omit_floating,
        *omit_fullscreen,
        *omit_minimized,
        *omit_tiling,
        state,
        config,
      ),
      InvokeCommand::WmDisableBindingMode { name } => {
        disable_binding_mode(name, state);
        Ok(())
      }
      InvokeCommand::WmEnableBindingMode { name } => {
        enable_binding_mode(name, state, config)
      }
      InvokeCommand::WmExit => state.emit_exit(),
      InvokeCommand::WmRedraw => {
        state
          .pending_sync
          .queue_container_to_redraw(state.root_container.clone());

        Ok(())
      }
      InvokeCommand::WmReloadConfig => reload_config(state, config),
      InvokeCommand::WmTogglePause => {
        toggle_pause(state, config);
        Ok(())
      }
    }
  }

  /// Runs cleanup tasks when the WM is exiting.
  pub(crate) fn cleanup(
    &mut self,
    config: &mut UserConfig,
    ipc_server: &mut IpcServer,
  ) {
    self.state.emit_event(WmEvent::ApplicationExiting);

    // Ensure that the WM is unpaused, otherwise, shutdown commands won't
    // get executed.
    self.state.is_paused = false;

    // Run user's shutdown commands.
    if let Err(err) = self.process_commands(
      &config.value.general.shutdown_commands.clone(),
      None,
      config,
    ) {
      tracing::warn!("Failed to run shutdown commands: {:?}", err);
    }

    // Emit remaining WM events before exiting.
    while let Ok(wm_event) = self.event_rx.try_recv() {
      tracing::info!(
        "Emitting WM event before shutting down: {:?}",
        wm_event
      );

      if let Err(err) = ipc_server.process_event(&wm_event) {
        tracing::warn!("{:?}", err);
      }
    }
  }
}

/// Whether `keybinding` may trigger at `now`, starting its `cooldown_ms`
/// when it may.
///
/// `cooldowns` holds when each keybinding on cooldown comes off it.
fn is_off_cooldown(
  cooldowns: &mut HashMap<Keybinding, Instant>,
  keybinding: &Keybinding,
  cooldown_ms: Option<u32>,
  now: Instant,
) -> bool {
  cooldowns.retain(|_, ready_at| *ready_at > now);

  if cooldowns.contains_key(keybinding) {
    return false;
  }

  if let Some(cooldown_ms) = cooldown_ms {
    cooldowns.insert(
      keybinding.clone(),
      now + Duration::from_millis(u64::from(cooldown_ms)),
    );
  }

  true
}

/// Presses the next due `send_keys_on_join` key combination in windows
/// that are in the foreground, retrying the others until they time out.
/// Once a window is done, the duplicate tabs it replaces are closed.
fn send_due_keys(state: &mut WmState) {
  let now = std::time::Instant::now();

  for mut pending in state.auto_stack.take_due_keys(now) {
    let Some(window) = state.window_from_native(&pending.native) else {
      close_duplicate_tabs(&pending.then_close);
      continue;
    };

    let Some(keybinding) = pending.keys.first() else {
      close_duplicate_tabs(&pending.then_close);
      continue;
    };

    let result = window.native().press_keys(keybinding.keys());

    match result {
      Ok(true) => {
        pending.keys.remove(0);

        if pending.keys.is_empty() {
          tracing::info!("Sent keys on join to window: {window}");
          close_duplicate_tabs(&pending.then_close);
        } else {
          state.auto_stack.retry_keys(pending, now);
        }
      }
      Ok(false) if pending.is_expired(now) => {
        tracing::info!(
          "Not sending keys on join to window, since it never got focus: \
           {window}"
        );
        close_duplicate_tabs(&pending.then_close);
      }
      Ok(false) => state.auto_stack.retry_keys(pending, now),
      Err(err) => {
        tracing::warn!("Failed to send keys on join to {window}: {err}");
        close_duplicate_tabs(&pending.then_close);
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use std::{
    collections::HashMap,
    time::{Duration, Instant},
  };

  use wm_platform::{Key, Keybinding};

  use super::is_off_cooldown;

  #[test]
  fn keybindings_cool_down_on_their_own() {
    let mut cooldowns = HashMap::new();
    let slow = Keybinding::new(vec![Key::Alt, Key::WheelDown]).unwrap();
    let fast = Keybinding::new(vec![Key::Alt, Key::WheelUp]).unwrap();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);

    assert!(is_off_cooldown(&mut cooldowns, &slow, Some(500), at(0)));
    assert!(!is_off_cooldown(&mut cooldowns, &slow, Some(500), at(100)));

    // Another keybinding's shorter cooldown doesn't cut it short.
    assert!(is_off_cooldown(&mut cooldowns, &fast, Some(100), at(200)));
    assert!(is_off_cooldown(&mut cooldowns, &fast, Some(100), at(400)));
    assert!(!is_off_cooldown(&mut cooldowns, &slow, Some(500), at(400)));

    assert!(is_off_cooldown(&mut cooldowns, &slow, Some(500), at(500)));
    assert!(is_off_cooldown(&mut cooldowns, &slow, None, at(1000)));
    assert!(is_off_cooldown(&mut cooldowns, &slow, None, at(1000)));
  }
}
