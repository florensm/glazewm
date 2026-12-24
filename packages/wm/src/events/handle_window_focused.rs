use anyhow::Context;
use tracing::info;
use wm_common::{DisplayState, WindowRuleEvent, WindowState, WmEvent};
use wm_platform::NativeWindow;

use crate::{
  commands::{
    container::set_focused_descendant,
    window::{
      restored_state, run_window_rules, set_window_urgency,
      update_window_state,
    },
    workspace::focus_workspace,
  },
  models::WorkspaceTarget,
  traits::{CommonGetters, WindowGetters},
  user_config::UserConfig,
  wm_state::WmState,
};

pub fn handle_window_focused(
  native_window: &NativeWindow,
  state: &mut WmState,
  config: &mut UserConfig,
) -> anyhow::Result<()> {
  let found_window = state.window_from_native(native_window);
  let focused_container =
    state.focused_container().context("No focused container.")?;

  // Update the focus sync state. If the OS focused window is not same as
  // the WM's focused container, then the focus is not synced.
  state.is_focus_synced = match focused_container.as_window_container() {
    Ok(window) => *window.native() == *native_window,
    _ => native_window.is_desktop_window(),
  };

  // Handle overriding focus on close/minimize. After a window is closed
  // or minimized, the OS or the closed application might automatically
  // switch focus to a different window. To force focus to go to the WM's
  // target focus container, we reassign any focus events 100ms after
  // close/minimize. This will cause focus to briefly flicker to the OS
  // focus target and then to the WM's focus target.
  if should_override_focus(state) {
    state.pending_sync.queue_focus_change();
    return Ok(());
  }

  // The echo of a focus change the WM has since moved on from, e.g. a
  // quick second `focus --direction`: hand focus back to the WM's target
  // rather than taking it as the user focusing the window.
  if let Some(window) = &found_window {
    let is_own_request = state
      .focus_requests
      .take(native_window.id(), std::time::Instant::now());

    if is_own_request && focused_container.id() != window.id() {
      info!("Ignoring focus event from an earlier focus change: {window}");
      state.pending_sync.queue_focus_change();
      return Ok(());
    }
  }

  // The owner of the window the WM is focusing, before that window's own
  // focus event: Windows activates the owner of an active window that is
  // hidden, e.g. a stack's tab left as another of its app's tabs is
  // shown, when the new tab's activation hasn't landed yet. Not the user
  // picking the owner: focus goes to the WM's target again.
  if let Ok(target) = focused_container.as_window_container() {
    let native_target = target.native();
    let is_owner_of_target =
      native_target.owner_window_id() == Some(native_window.id());

    if is_owner_of_target
      && state
        .focus_requests
        .is_pending(native_target.id(), std::time::Instant::now())
    {
      info!("Focus went to the owner of {target}, focusing it again.");
      state.pending_sync.queue_focus_change();
      return Ok(());
    }
  }

  // Ignore the focus event if window is being hidden by the WM.
  if let Some(window) = &found_window {
    if window.display_state() == DisplayState::Hiding {
      return Ok(());
    }
  }

  // Focus effect should be updated for any change in focus that shouldn't
  // be overwritten. The incoming focus event at this point is either:
  //  1. WM's focus container (window or workspace). This is the desktop
  //     window in the case of a workspace.
  //  2. An ignored window.
  //  3. A window that received manual focus.
  state.pending_sync.queue_focused_effect_update();

  if let Some(window) = found_window {
    let workspace = window.workspace().context("No workspace")?;

    // Handle focus events from windows on hidden workspaces. For example,
    // if Discord is forcefully shown by the OS when it's on a hidden
    // workspace, mark it as urgent and revert focus to the WM's focus
    // target instead of following the window to its workspace.
    //
    // NOTE: The window's display state is not checked here, since the OS
    // uncloaks a window as part of giving it foreground; by the time this
    // event arrives, the window is no longer marked as hidden.
    if config.value.general.ignore_focus_steal && !workspace.is_displayed()
    {
      info!("Ignoring focus steal from off-screen window: {window}");

      set_window_urgency(&window, true, state)?;

      // Re-hide the window that the OS uncloaked, and hand focus back to
      // the WM's focus target.
      state.pending_sync.queue_container_to_redraw(window);
      state.pending_sync.queue_focus_change();

      return Ok(());
    }

    // Focusing a window is an acknowledgement of its attention request.
    set_window_urgency(&window, false, state)?;

    // Native focus has been synced to the WM's focused container.
    if focused_container == window.clone().into() {
      state.is_focus_synced = true;
      state.pending_sync.queue_workspace_to_reorder(workspace);
      return Ok(());
    }

    info!("Window manually focused: {window}");

    // Handle focus events from windows on hidden workspaces. For example,
    // if Discord is forcefully shown by the OS when it's on a hidden
    // workspace, switch focus to Discord's workspace.
    if window.display_state() == DisplayState::Hidden
      && !workspace.is_displayed()
    {
      info!("Focusing off-screen window: {window}");

      focus_workspace(
        WorkspaceTarget::Name(workspace.config().name),
        state,
        config,
      )?;
    }

    // Update the WM's focus state.
    set_focused_descendant(&window.clone().into(), None);

    // If the focused window is inside a stack, queue all children for
    // redraw so the newly-active child is uncloaked and siblings are
    // cloaked. This handles OS-driven focus (e.g. taskbar click on a
    // cloaked stack window after a lock/unlock cycle).
    let stack = window.parent().and_then(|p| p.as_stack().cloned());
    if let Some(stack) = &stack {
      state
        .pending_sync
        .queue_containers_to_redraw(stack.windows());
    }

    // A tab of a minimized stack activated by the OS (e.g. from the
    // taskbar) restores the whole stack.
    let window = match &stack {
      Some(stack)
        if window.state() == WindowState::Minimized
          && !window.native().is_minimized() =>
      {
        let target_state = restored_state(stack, config);
        update_window_state(window, target_state, state, config)?
      }
      _ => window,
    };

    // Run window rules for focus events.
    let rules_result = run_window_rules(
      window.clone(),
      &WindowRuleEvent::Focus,
      state,
      config,
    );

    state.is_focus_synced = true;
    state.pending_sync.queue_workspace_to_reorder(workspace);

    // Broadcast the focus change event.
    state.emit_event(WmEvent::FocusChanged {
      focused_container: window.to_dto()?,
    });

    rules_result?;
  }

  Ok(())
}

/// Returns true if focus should be reassigned to the WM's focus container.
fn should_override_focus(state: &WmState) -> bool {
  let has_recent_unmanage = state
    .unmanaged_or_minimized_timestamp
    .is_some_and(|time| time.elapsed().as_millis() < 100);

  has_recent_unmanage && !state.is_focus_synced
}
