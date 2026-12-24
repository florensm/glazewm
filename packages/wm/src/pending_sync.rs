use std::collections::{HashMap, HashSet};

use uuid::Uuid;
use wm_common::WorkspaceSwitchDirection;

use crate::{
  animation::MakingWay,
  models::{Container, Workspace},
  traits::CommonGetters,
};

#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct PendingSync {
  /// Containers (and their descendants) that have a pending redraw.
  containers_to_redraw: HashMap<Uuid, Container>,

  /// Windows that were in a container as it was queued. A change to the
  /// tree before the sync can take them out of it, e.g. by flattening it
  /// into its parent, and they still need their redraw.
  windows_to_redraw: HashSet<Uuid>,

  /// Workspaces where z-order should be updated. Windows that match the
  /// focused window's state should be brought to the front.
  workspaces_to_reorder: Vec<Workspace>,

  /// Whether native focus should be reassigned to the WM's focused
  /// container.
  needs_focus_update: bool,

  /// Whether window effect for the focused window should be updated.
  needs_focused_effect_update: bool,

  /// Whether window effects for all windows should be updated.
  needs_all_effects_update: bool,

  /// Whether to jump the cursor to the focused container (if enabled in
  /// user config).
  needs_cursor_jump: bool,

  /// Whether stack tab bars need redrawing and restacking for a change
  /// that doesn't move any window (e.g. a tab's urgency, or the end of a
  /// drag that raised the stack's window).
  needs_tab_bar_update: bool,

  /// Window IDs on the incoming workspace that should slide in.
  workspace_switch_incoming: HashSet<Uuid>,

  /// Window IDs on the outgoing workspace that should slide out.
  workspace_switch_outgoing: HashSet<Uuid>,

  /// Slide direction for the current workspace switch.
  ///
  /// `+1` means the target workspace has a higher config index (incoming
  /// slides in from the right, outgoing slides out to the left). `-1`
  /// means the opposite. `0` means no directional preference (fade in
  /// place).
  workspace_switch_direction: i32,

  /// Slide axis for the current workspace switch: the configured one, or
  /// vertical to and from the special workspace.
  workspace_switch_axis: WorkspaceSwitchDirection,

  /// Window IDs that just underwent a tiling/floating state change this
  /// sync cycle. Used by `platform_sync` to allow `window_move`
  /// animations across the state boundary (e.g. tiling → floating or
  /// floating → tiling).
  window_state_changes: HashSet<Uuid>,

  /// Window IDs whose fullscreen state was changed by a WM command this
  /// sync cycle (`set-fullscreen` / `toggle-fullscreen`), as opposed to
  /// the app driving itself fullscreen.
  ///
  /// Gates the one exception to the blanket "never animate fullscreen
  /// windows" rule. That rule exists because exclusive-fullscreen games
  /// mode-set the display, and cloaking one behind a surrogate kicks it
  /// out of fullscreen, reverts the resolution and re-triggers the
  /// relayout in a loop. An app driving itself fullscreen is detected
  /// in `handle_window_moved_or_resized` and routed through
  /// `update_window_state` -- the same path a WM command takes -- so
  /// `window_state_changes` alone cannot tell the two apart. Only the
  /// command path sets this, so a mode-setting game never reaches the
  /// animated path.
  wm_fullscreen_toggles: HashSet<Uuid>,

  /// Window IDs that just came back from being minimized this sync cycle.
  ///
  /// `platform_sync` plays the `window_minimize` transition inwards for
  /// these -- the same entry animation `window_open` uses for a
  /// brand-new window. A restore cannot be inferred from
  /// `previous_target.is_none()` the way an open can, because a
  /// restored window kept the target position it had before it was
  /// minimized.
  window_restores: HashSet<Uuid>,

  /// Window IDs placed without animation this sync cycle, e.g. one
  /// joining a stack, which lands as a tab switch shows its tab: at
  /// once.
  window_snaps: HashSet<Uuid>,

  /// Whether animations should be skipped for this sync cycle.
  ///
  /// Set on display setting changes: animating a relayout caused by a
  /// resolution or working-area change is visually meaningless, and the
  /// cloak/surrogate mechanism would kick exclusive-fullscreen games out
  /// of fullscreen (reverting the resolution and re-triggering the
  /// event in a loop). In-flight animations of redrawn windows are
  /// cancelled and their windows snap to their target rect.
  animations_suppressed: bool,

  /// A window leaving this sync cycle, closed or minimized on a peek,
  /// that the relayout's tiles make way for in step with.
  making_way: Option<MakingWay>,
}

impl PendingSync {
  pub fn has_changes(&self) -> bool {
    !self.containers_to_redraw.is_empty()
      || !self.workspaces_to_reorder.is_empty()
      || self.needs_focus_update
      || self.needs_focused_effect_update
      || self.needs_all_effects_update
      || self.needs_cursor_jump
      || self.needs_tab_bar_update
  }

  pub fn clear(&mut self) -> &mut Self {
    self.containers_to_redraw.clear();
    self.windows_to_redraw.clear();
    self.workspaces_to_reorder.clear();
    self.needs_focus_update = false;
    self.needs_focused_effect_update = false;
    self.needs_all_effects_update = false;
    self.needs_cursor_jump = false;
    self.needs_tab_bar_update = false;
    self.workspace_switch_incoming.clear();
    self.workspace_switch_outgoing.clear();
    self.workspace_switch_direction = 0;
    self.workspace_switch_axis = WorkspaceSwitchDirection::default();
    self.window_state_changes.clear();
    self.wm_fullscreen_toggles.clear();
    self.window_restores.clear();
    self.window_snaps.clear();
    self.animations_suppressed = false;
    self.making_way = None;
    self
  }

  pub fn queue_container_to_redraw<T>(&mut self, container: T) -> &mut Self
  where
    T: Into<Container>,
  {
    let container: Container = container.into();
    self.windows_to_redraw.extend(window_ids(&container));
    self.containers_to_redraw.insert(container.id(), container);
    self
  }

  pub fn queue_containers_to_redraw<I, T>(
    &mut self,
    containers: I,
  ) -> &mut Self
  where
    I: IntoIterator<Item = T>,
    T: Into<Container>,
  {
    for container in containers {
      self.queue_container_to_redraw(container);
    }

    self
  }

  /// Replaces the redraw queue with `containers`.
  pub fn replace_containers_to_redraw<I, T>(
    &mut self,
    containers: I,
  ) -> &mut Self
  where
    I: IntoIterator<Item = T>,
    T: Into<Container>,
  {
    self.containers_to_redraw.clear();
    self.windows_to_redraw.clear();
    self.queue_containers_to_redraw(containers)
  }

  /// Takes back the redraw of `container`, unless another container it is
  /// in is queued.
  pub fn dequeue_container_from_redraw<T>(
    &mut self,
    container: T,
  ) -> &mut Self
  where
    T: Into<Container>,
  {
    let container: Container = container.into();
    for id in window_ids(&container) {
      self.windows_to_redraw.remove(&id);
    }
    self.containers_to_redraw.remove(&container.id());
    self
  }

  pub fn queue_workspace_to_reorder(
    &mut self,
    workspace: Workspace,
  ) -> &mut Self {
    self.workspaces_to_reorder.push(workspace);
    self
  }

  pub fn queue_focus_change(&mut self) -> &mut Self {
    self.needs_focus_update = true;
    self
  }

  pub fn queue_focused_effect_update(&mut self) -> &mut Self {
    self.needs_focused_effect_update = true;
    self
  }

  pub fn queue_all_effects_update(&mut self) -> &mut Self {
    self.needs_all_effects_update = true;
    self
  }

  pub fn queue_cursor_jump(&mut self) -> &mut Self {
    self.needs_cursor_jump = true;
    self
  }

  pub fn queue_tab_bar_update(&mut self) -> &mut Self {
    self.needs_tab_bar_update = true;
    self
  }

  pub fn needs_focus_update(&self) -> bool {
    self.needs_focus_update
  }

  pub fn needs_focused_effect_update(&self) -> bool {
    self.needs_focused_effect_update
  }

  pub fn needs_all_effects_update(&self) -> bool {
    self.needs_all_effects_update
  }

  pub fn needs_cursor_jump(&self) -> bool {
    self.needs_cursor_jump
  }

  pub fn needs_tab_bar_update(&self) -> bool {
    self.needs_tab_bar_update
  }

  pub fn containers_to_redraw(&self) -> &HashMap<Uuid, Container> {
    &self.containers_to_redraw
  }

  /// Ids of the windows to redraw: those in the queued containers, now or
  /// as they were queued.
  pub fn window_ids_to_redraw(&self) -> HashSet<Uuid> {
    self
      .containers_to_redraw
      .values()
      .flat_map(window_ids)
      .chain(self.windows_to_redraw.iter().copied())
      .collect()
  }

  pub fn workspaces_to_reorder(&self) -> &Vec<Workspace> {
    &self.workspaces_to_reorder
  }

  /// Marks a window as having just changed tiling/floating state this
  /// cycle.
  pub fn mark_window_state_change(&mut self, id: Uuid) -> &mut Self {
    self.window_state_changes.insert(id);
    self
  }

  /// Returns `true` if the window changed tiling/floating state this
  /// cycle.
  pub fn is_window_state_change(&self, id: &Uuid) -> bool {
    self.window_state_changes.contains(id)
  }

  /// Marks a window's fullscreen state as changed by a WM command, rather
  /// than by the app driving itself fullscreen.
  pub fn mark_wm_fullscreen_toggle(&mut self, id: Uuid) -> &mut Self {
    self.wm_fullscreen_toggles.insert(id);
    self
  }

  /// Returns `true` if a WM command changed this window's fullscreen state
  /// this cycle.
  pub fn is_wm_fullscreen_toggle(&self, id: &Uuid) -> bool {
    self.wm_fullscreen_toggles.contains(id)
  }

  /// Marks a window as having just been restored from minimized.
  pub fn mark_window_restore(&mut self, id: Uuid) -> &mut Self {
    self.window_restores.insert(id);
    self
  }

  /// Returns `true` if this window came back from minimized this cycle.
  pub fn is_window_restore(&self, id: &Uuid) -> bool {
    self.window_restores.contains(id)
  }

  /// Marks a window to be placed without animation this cycle.
  pub fn mark_window_snap(&mut self, id: Uuid) -> &mut Self {
    self.window_snaps.insert(id);
    self
  }

  /// Returns `true` if this window is placed without animation this cycle.
  pub fn is_window_snap(&self, id: &Uuid) -> bool {
    self.window_snaps.contains(id)
  }

  /// Registers a window as an incoming workspace-switch target.
  pub fn setup_workspace_switch_incoming(
    &mut self,
    window_id: Uuid,
  ) -> &mut Self {
    self.workspace_switch_incoming.insert(window_id);
    self
  }

  /// Registers a window as an outgoing workspace-switch window.
  pub fn setup_workspace_switch_outgoing(
    &mut self,
    window_id: Uuid,
  ) -> &mut Self {
    self.workspace_switch_outgoing.insert(window_id);
    self
  }

  /// Returns `true` if the window is an incoming workspace-switch window.
  pub fn is_workspace_switch_incoming(&self, window_id: &Uuid) -> bool {
    self.workspace_switch_incoming.contains(window_id)
  }

  /// Returns `true` if the window is an outgoing workspace-switch window.
  pub fn is_workspace_switch_outgoing(&self, window_id: &Uuid) -> bool {
    self.workspace_switch_outgoing.contains(window_id)
  }

  /// Sets the slide direction and axis for the current workspace switch.
  pub fn set_workspace_switch_direction(
    &mut self,
    direction: i32,
    axis: WorkspaceSwitchDirection,
  ) -> &mut Self {
    self.workspace_switch_direction = direction;
    self.workspace_switch_axis = axis;
    self
  }

  /// Returns the slide direction for the current workspace switch.
  pub fn workspace_switch_direction(&self) -> i32 {
    self.workspace_switch_direction
  }

  /// Returns the slide axis for the current workspace switch.
  pub fn workspace_switch_axis(&self) -> &WorkspaceSwitchDirection {
    &self.workspace_switch_axis
  }

  /// Suppresses animations for this sync cycle (see
  /// `animations_suppressed` field docs).
  pub fn suppress_animations(&mut self) -> &mut Self {
    self.animations_suppressed = true;
    self
  }

  /// Returns `true` if animations should be skipped for this sync cycle.
  pub fn animations_suppressed(&self) -> bool {
    self.animations_suppressed
  }

  /// Notes a window leaving this cycle that the relayout makes way for.
  /// The first one noted is kept.
  pub fn make_way(&mut self, way: MakingWay) -> &mut Self {
    self.making_way.get_or_insert(way);
    self
  }

  pub fn making_way(&self) -> Option<&MakingWay> {
    self.making_way.as_ref()
  }
}

/// Ids of the windows in `container`, itself included.
fn window_ids(container: &Container) -> impl Iterator<Item = Uuid> {
  container
    .self_and_descendants()
    .filter(|container| container.as_window_container().is_ok())
    .map(|container| container.id())
}

#[cfg(test)]
mod tests {
  use uuid::Uuid;

  use super::PendingSync;
  use crate::{
    commands::container::flatten_split_container,
    models::{SplitContainer, TilingWindow, Workspace},
    traits::CommonGetters,
  };

  /// Two windows in a split of a workspace.
  fn setup() -> (Workspace, SplitContainer, [TilingWindow; 2]) {
    let windows =
      [TilingWindow::mock().call(), TilingWindow::mock().call()];
    let split = SplitContainer::mock()
      .tiling_containers(
        windows.iter().map(|window| window.clone().into()).collect(),
      )
      .call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![split.clone().into()])
      .call();

    (workspace, split, windows)
  }

  fn queued(pending_sync: &PendingSync) -> Vec<Uuid> {
    let mut ids = pending_sync
      .window_ids_to_redraw()
      .into_iter()
      .collect::<Vec<_>>();
    ids.sort();
    ids
  }

  fn sorted(windows: &[TilingWindow]) -> Vec<Uuid> {
    let mut ids =
      windows.iter().map(CommonGetters::id).collect::<Vec<_>>();
    ids.sort();
    ids
  }

  #[test]
  fn windows_of_a_container_flattened_since_are_redrawn() {
    let (_workspace, split, windows) = setup();
    let mut pending_sync = PendingSync::default();

    pending_sync.queue_container_to_redraw(split.clone());
    flatten_split_container(split).unwrap();
    assert_eq!(queued(&pending_sync), sorted(&windows));

    pending_sync.clear();
    assert!(queued(&pending_sync).is_empty());
  }

  #[test]
  fn windows_joining_a_queued_container_are_redrawn() {
    let (workspace, _split, windows) = setup();
    let mut pending_sync = PendingSync::default();
    pending_sync.queue_container_to_redraw(workspace.clone());

    let joined = TilingWindow::mock().call();
    crate::commands::container::attach_container(
      &joined.clone().into(),
      &workspace.into(),
      None,
    )
    .unwrap();

    let [first, second] = windows;
    assert_eq!(queued(&pending_sync), sorted(&[first, second, joined]));
  }

  #[test]
  fn a_dequeued_window_is_left_alone_once_out_of_its_container() {
    let (_workspace, split, [dragged, other]) = setup();
    let mut pending_sync = PendingSync::default();
    pending_sync.queue_container_to_redraw(split);

    crate::commands::container::detach_container(dragged.clone().into())
      .unwrap();
    pending_sync.dequeue_container_from_redraw(dragged);

    assert_eq!(queued(&pending_sync), vec![other.id()]);
  }
}
