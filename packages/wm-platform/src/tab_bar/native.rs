use std::sync::OnceLock;

use windows::{
  core::{w, PCWSTR, PWSTR},
  Win32::{
    Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
    UI::{
      Controls::{
        InitCommonControlsEx, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX,
        NMHDR, NMTTDISPINFOW, TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW,
        TTM_DELTOOLW, TTM_POP, TTM_SETMAXTIPWIDTH, TTN_GETDISPINFOW,
        TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
      },
      Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
        TRACKMOUSEEVENT,
      },
      WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, GetCursorPos, GetSystemMetrics,
        GetWindow, GetWindowLongPtrW, PostMessageW, SendMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        TrackPopupMenu, CREATESTRUCTW, GWLP_USERDATA, GW_HWNDNEXT,
        GW_HWNDPREV, MA_NOACTIVATE, MF_STRING, SM_CXDRAG, SM_CYDRAG,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE,
        SW_HIDE, SW_SHOWNOACTIVATE, TPM_NONOTIFY, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, WINDOW_STYLE, WM_APP, WM_CAPTURECHANGED,
        WM_CLOSE, WM_CREATE, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_NOTIFY, WM_RBUTTONUP, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
      },
    },
  },
};

use crate::{
  overlays::window::OverlayKind,
  surface::Surface,
  tab_bar::{
    layout::{TabAction, TabHit, TabLayout, TabLayoutParams, TabRect},
    paint::{paint_tab_bar, TabBarView},
  },
  window_class::{self, mouse_position},
  window_icons, Dispatcher, Rect, TabCloseMode, TabFrame,
};

/// Posted with a `Box<TabFrame>` in `WPARAM` to show the bar with new
/// contents.
const WM_UPDATE_TABS: u32 = WM_APP + 1;

/// Posted to hide the bar.
const WM_HIDE_TABS: u32 = WM_APP + 2;

/// Posted by the icon thread once an icon is cached.
const WM_ICON_READY: u32 = WM_APP + 3;

/// Posted to put the bar back behind its anchor if it was pushed away.
const WM_RESTACK_TABS: u32 = WM_APP + 4;

/// Bound on the walk over the overlays behind the anchor; a window has at
/// most a backdrop and a border.
const MAX_OVERLAY_WALK: usize = 8;

/// Windows logged above and below a bar that couldn't be restacked.
const Z_ORDER_LOG_DEPTH: usize = 5;

const MENU_CLOSE: usize = 1;
const MENU_DETACH: usize = 2;
const MENU_FLOAT: usize = 3;

static CLASS_REGISTERED: OnceLock<()> = OnceLock::new();

/// A tab being dragged with the left button.
struct Drag {
  index: usize,
  start: (i32, i32),
  current: (i32, i32),
  is_moving: bool,
}

/// State of a bar, owned by its window on the event-loop thread.
struct BarState {
  frame: Option<TabFrame>,
  layout: TabLayout,
  hover: TabHit,
  is_tracking_leave: bool,
  pressed_close: Option<usize>,
  drag: Option<Drag>,
  /// Tooltip control showing the full title of a cut-off tab.
  tooltip: HWND,
  /// Tooltip tools registered, one per tab, with the tab index as ID.
  tool_count: usize,
  /// Per tab index, whether its title didn't fit, as of the last render.
  truncated: Vec<bool>,
  /// Text handed to the tooltip; must outlive the notification.
  tooltip_text: Vec<u16>,
  /// Whether the last restack didn't leave the bar behind its anchor, so
  /// that a failure is logged once rather than on every retry.
  is_misplaced: bool,
  /// The bar as last painted, shown again as is while only its place on
  /// screen changes, e.g. on every frame of an animation.
  picture: Option<Surface>,
  on_action: Box<dyn Fn(TabAction) + Send + 'static>,
}

/// A stack's tab bar: a layered popup on the thread of the dispatcher it
/// is created with, which handles its input and draws it.
///
/// The WM thread only ever posts to it, since a synchronous call could
/// deadlock with that thread waiting on the WM.
pub struct NativeStackTabBar {
  hwnd: isize,
  /// Frame last posted, to skip posting identical ones every animation
  /// tick. `None` while hidden.
  last_frame: Option<TabFrame>,
  /// Whether it is cloaked, drawn only by a copy (see
  /// [`set_cloaked`](Self::set_cloaked)).
  is_cloaked: bool,
}

// SAFETY: Only the raw handle is kept, used to post messages, which is
// allowed from any thread.
unsafe impl Send for NativeStackTabBar {}

impl NativeStackTabBar {
  /// Creates a hidden tab bar on `dispatcher`'s thread. `on_action` is
  /// called on that thread for each user action.
  pub fn create(
    dispatcher: &Dispatcher,
    on_action: Box<dyn Fn(TabAction) + Send + 'static>,
  ) -> crate::Result<Self> {
    let state = Box::new(BarState {
      frame: None,
      layout: TabLayout::new(&TabLayoutParams {
        top: 0,
        width: 0,
        height: 0,
        tab_count: 0,
        active_index: 0,
        min_tab_width: 0,
        max_tab_width: 0,
        icon_only_width: 0,
        close_min_width: 0,
        show_icons: false,
      }),
      hover: TabHit::Empty,
      is_tracking_leave: false,
      pressed_close: None,
      drag: None,
      tooltip: HWND(0),
      tool_count: 0,
      truncated: Vec::new(),
      tooltip_text: vec![0],
      is_misplaced: false,
      picture: None,
      on_action,
    });

    // Passed as an integer so the closure is `Send`.
    let state_ptr = Box::into_raw(state) as usize;

    let hwnd =
      dispatcher.dispatch_sync(move || -> crate::Result<isize> {
        ensure_class_registered();

        // SAFETY: The class is registered above. `state_ptr` is owned by
        // the window from here on and freed in `WM_DESTROY`.
        let hwnd = unsafe {
          CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("WindowManager_TabBar"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            Some(state_ptr as *const std::ffi::c_void),
          )
        };

        if hwnd.0 == 0 {
          // SAFETY: Creation failed, so nothing else took ownership.
          unsafe { drop(Box::from_raw(state_ptr as *mut BarState)) };
          return Err(crate::Error::Platform(
            "Failed to create tab bar window.".to_string(),
          ));
        }

        // SAFETY: The window owns the state now and lives on this thread,
        // where it is only touched from here and its window procedure.
        unsafe {
          (*(state_ptr as *mut BarState)).tooltip = create_tooltip();
        }

        Ok(hwnd.0)
      })??;

    Ok(Self {
      hwnd,
      last_frame: None,
      is_cloaked: false,
    })
  }

  /// The bar's window, e.g. for a thumbnail of it.
  #[must_use]
  pub fn hwnd(&self) -> HWND {
    HWND(self.hwnd)
  }

  /// Whether the bar is shown, as last posted.
  #[must_use]
  pub fn is_shown(&self) -> bool {
    self.last_frame.is_some()
  }

  /// Cloaks or uncloaks the bar, from the calling thread, so it lands in
  /// step with the thumbnails drawn there: cloaked, DWM still composes it,
  /// so a copy of it on a peek's surface goes on showing it as it is
  /// painted, while the bar itself shows nowhere.
  pub fn set_cloaked(&mut self, cloaked: bool) {
    if self.is_cloaked == cloaked {
      return;
    }

    let cloak = BOOL::from(cloaked);
    // SAFETY: The attribute matches its documented `BOOL` size. A
    // destroyed window just fails.
    let result = unsafe {
      DwmSetWindowAttribute(
        HWND(self.hwnd),
        DWMWA_CLOAK,
        std::ptr::from_ref(&cloak).cast(),
        u32::try_from(std::mem::size_of::<BOOL>()).unwrap_or(4),
      )
    };
    if let Err(err) = result {
      tracing::warn!("Failed to cloak a tab bar: {err}");
    }
    self.is_cloaked = cloaked;
  }

  /// Shows the bar with `frame`. `restack` puts it back behind its anchor
  /// even if nothing else changed, e.g. after a focus change.
  pub fn update(&mut self, frame: TabFrame, restack: bool) {
    // Cut off entirely, e.g. with a column scrolled past its monitor.
    if frame.visible_rect().is_none() {
      self.hide();
      return;
    }

    if self.last_frame.as_ref() == Some(&frame) {
      if restack {
        self.keep_behind_anchor();
      }
      return;
    }

    self.last_frame = Some(frame.clone());
    let frame = Box::into_raw(Box::new(frame));

    // SAFETY: Once posted, ownership of the frame passes to the window
    // procedure, which frees it.
    let is_posted = unsafe {
      PostMessageW(
        HWND(self.hwnd),
        WM_UPDATE_TABS,
        WPARAM(frame as usize),
        LPARAM(isize::from(restack)),
      )
    }
    .is_ok();

    if !is_posted {
      // SAFETY: The post failed (e.g. the window is gone), so the frame is
      // still this side's.
      drop(unsafe { Box::from_raw(frame) });
    }
  }

  /// Puts the shown bar back behind its anchor, if other windows were
  /// raised in between (e.g. an app restacking its own windows).
  pub fn keep_behind_anchor(&self) {
    if self.last_frame.is_none() {
      return;
    }

    // SAFETY: Posting to a destroyed window just fails.
    unsafe {
      let _ = PostMessageW(
        HWND(self.hwnd),
        WM_RESTACK_TABS,
        WPARAM(0),
        LPARAM(0),
      );
    }
  }

  /// Hides the bar.
  pub fn hide(&mut self) {
    if self.last_frame.take().is_none() {
      return;
    }

    // SAFETY: Posting to a destroyed window just fails.
    unsafe {
      let _ =
        PostMessageW(HWND(self.hwnd), WM_HIDE_TABS, WPARAM(0), LPARAM(0));
    }
  }
}

impl Drop for NativeStackTabBar {
  fn drop(&mut self) {
    // SAFETY: Posting to a destroyed window just fails.
    unsafe {
      let _ =
        PostMessageW(HWND(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
  }
}

fn ensure_class_registered() {
  window_class::ensure_class_registered(
    &CLASS_REGISTERED,
    w!("WindowManager_TabBar"),
    wnd_proc,
  );
}

/// Creates the tooltip control of a bar, to be destroyed along with it.
///
/// Unowned: Windows keeps owned windows above their owner, and with this
/// always-on-top tooltip owned by the bar, it silently ignored every
/// z-order change of the bar (even into the always-on-top band). The bar
/// then stayed below the windows around it.
///
/// # Safety
///
/// Must be called on the bar's thread.
unsafe fn create_tooltip() -> HWND {
  static COMMON_CONTROLS: OnceLock<()> = OnceLock::new();
  COMMON_CONTROLS.get_or_init(|| {
    let controls = INITCOMMONCONTROLSEX {
      dwSize: u32::try_from(std::mem::size_of::<INITCOMMONCONTROLSEX>())
        .unwrap_or_default(),
      dwICC: ICC_WIN95_CLASSES,
    };
    let _ = InitCommonControlsEx(&raw const controls);
  });

  let tooltip = CreateWindowExW(
    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
    TOOLTIPS_CLASSW,
    PCWSTR::null(),
    WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP),
    0,
    0,
    0,
    0,
    None,
    None,
    None,
    None,
  );

  // Long titles wrap rather than spanning the screen.
  SendMessageW(tooltip, TTM_SETMAXTIPWIDTH, WPARAM(0), LPARAM(600));
  tooltip
}

/// Info of the tooltip tool for tab `index` of `bar`.
fn tool_info(bar: HWND, index: usize, rect: TabRect) -> TTTOOLINFOW {
  TTTOOLINFOW {
    cbSize: u32::try_from(std::mem::size_of::<TTTOOLINFOW>())
      .unwrap_or_default(),
    uFlags: TTF_SUBCLASS,
    hwnd: bar,
    uId: index,
    rect: RECT {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
    },
    // `LPSTR_TEXTCALLBACKW`: the text is asked for when shown.
    lpszText: PWSTR(std::ptr::without_provenance_mut(usize::MAX)),
    ..Default::default()
  }
}

impl BarState {
  /// Registers one tooltip tool per tab, over the tab's current slot.
  ///
  /// # Safety
  ///
  /// `bar` must be the bar's window, called on its thread.
  unsafe fn sync_tooltip_tools(&mut self, bar: HWND) {
    if self.tooltip.0 == 0 {
      return;
    }

    for index in 0..self.tool_count {
      let info = tool_info(bar, index, TabRect::default());
      SendMessageW(
        self.tooltip,
        TTM_DELTOOLW,
        WPARAM(0),
        LPARAM(std::ptr::addr_of!(info) as isize),
      );
    }

    let order = self.display_order();
    for (position, index) in order.iter().enumerate() {
      let Some(slot) = self.layout.slots.get(position) else {
        continue;
      };

      let info = tool_info(bar, *index, self.to_client(slot.pill));
      SendMessageW(
        self.tooltip,
        TTM_ADDTOOLW,
        WPARAM(0),
        LPARAM(std::ptr::addr_of!(info) as isize),
      );
    }

    self.tool_count = order.len();
  }

  /// Points `info` at the full title of its tab if it was cut off, and
  /// at an empty text, which shows no tooltip, otherwise.
  fn fill_tooltip(&mut self, info: &mut NMTTDISPINFOW) {
    let index = info.hdr.idFrom;
    let title = self
      .frame
      .as_ref()
      .and_then(|frame| frame.tabs.get(index))
      .filter(|_| self.truncated.get(index).copied().unwrap_or(false))
      .map_or_else(String::new, |tab| tab.title.clone());

    self.tooltip_text = title.encode_utf16().chain([0]).collect();
    info.lpszText = PWSTR(self.tooltip_text.as_mut_ptr());
  }

  fn origin(&self) -> (i32, i32) {
    self.frame.as_ref().map_or((0, 0), window_origin)
  }

  /// Cursor position `(x, y)` in the bar's window, in the tab layout.
  fn to_layout(&self, (x, y): (i32, i32)) -> (i32, i32) {
    let (dx, dy) = self.origin();
    (x + dx, y + dy)
  }

  /// `rect` of the tab layout in the bar's window.
  fn to_client(&self, rect: TabRect) -> TabRect {
    let (dx, dy) = self.origin();
    TabRect {
      left: rect.left - dx,
      top: rect.top - dy,
      right: rect.right - dx,
      bottom: rect.bottom - dy,
    }
  }

  fn relayout(&mut self) {
    if let Some(frame) = &self.frame {
      self.layout = TabLayout::for_frame(frame);
    }
  }

  fn is_close_visible(&self, index: usize) -> bool {
    let Some(frame) = &self.frame else {
      return false;
    };

    match frame.style.close_button {
      TabCloseMode::Always => true,
      TabCloseMode::Never => false,
      TabCloseMode::Hover => {
        index == frame.active_index
          || matches!(
            self.hover,
            TabHit::Tab(hovered) | TabHit::Close(hovered) if hovered == index
          )
      }
    }
  }

  /// Order in which tabs are drawn: the dragged tab shown at the slot it
  /// would be dropped into.
  fn display_order(&self) -> Vec<usize> {
    let count = self.layout.slots.len();
    let mut order = (0..count).collect::<Vec<_>>();

    if let Some(drag) = self.drag.as_ref().filter(|drag| drag.is_moving) {
      let to = self.layout.drop_index(drag.current.0);
      if drag.index < count {
        let index = order.remove(drag.index);
        order.insert(to.min(count - 1), index);
      }
    }

    order
  }
}

/// Offset of the bar's window within `frame`'s `outer_rect`, which the tab
/// layout is relative to: non-zero where `clip` cuts it off.
fn window_origin(frame: &TabFrame) -> (i32, i32) {
  frame.visible_rect().map_or((0, 0), |visible| {
    (
      visible.left - frame.outer_rect.left,
      visible.top - frame.outer_rect.top,
    )
  })
}

/// Paints the bar into a new picture and shows it.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn render(hwnd: HWND, state: &mut BarState) {
  paint(hwnd, state);
  show(hwnd, state);
}

/// Paints the bar into a new picture, the size of its frame's
/// `outer_rect`.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn paint(hwnd: HWND, state: &mut BarState) {
  state.picture = None;

  let Some(frame) = state.frame.clone() else {
    return;
  };

  let outer = &frame.outer_rect;
  let Some(mut surface) = Surface::new(outer.width(), outer.height())
  else {
    return;
  };

  let order = state.display_order();
  let close_visible = (0..frame.tabs.len())
    .map(|index| state.is_close_visible(index))
    .collect::<Vec<_>>();
  let view = TabBarView {
    layout: &state.layout,
    order: &order,
    hover: state.hover,
    dragged: state
      .drag
      .as_ref()
      .filter(|drag| drag.is_moving)
      .map(|drag| drag.index),
    close_visible: &close_visible,
  };

  state.truncated =
    paint_tab_bar(&mut surface, &frame, &view, (hwnd, WM_ICON_READY));
  state.picture = Some(surface);
}

/// Shows the part of the bar's picture inside its frame's clip, where the
/// frame puts it.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn show(hwnd: HWND, state: &BarState) {
  let (Some(frame), Some(picture)) = (&state.frame, &state.picture) else {
    return;
  };

  // Only ever unset for frames `update` hides instead of posting.
  let Some(visible) = frame.visible_rect() else {
    return;
  };

  let (x, y) = window_origin(frame);
  let part = Rect::from_xy(x, y, visible.width(), visible.height());
  let position = POINT {
    x: visible.x(),
    y: visible.y(),
  };
  if let Err(err) = picture.show_part_on(hwnd, &part, position) {
    tracing::warn!("Failed to draw tab bar: {err}");
  }
}

/// Applies a newly posted frame.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn apply_frame(
  hwnd: HWND,
  state: &mut BarState,
  frame: TabFrame,
  restack: bool,
) {
  let was_visible = state.frame.is_some();
  let previous = state.frame.replace(frame);

  // Icons of windows no longer shown are dropped, and so are the icons of
  // windows whose title changed, since apps tend to change both together.
  if let (Some(previous), Some(current)) = (&previous, &state.frame) {
    for old in &previous.tabs {
      let is_unchanged = current
        .tabs
        .iter()
        .any(|new| new.hwnd == old.hwnd && new.title == old.title);
      if !is_unchanged {
        window_icons::invalidate(old.hwnd);
      }
    }
  }

  let draws_alike = previous
    .as_ref()
    .zip(state.frame.as_ref())
    .is_some_and(|(previous, current)| previous.draws_like(current));

  if draws_alike && state.picture.is_some() {
    // Tooltip tools are placed in the bar's window, which a new clip
    // moves the tabs within.
    if previous.as_ref().map(window_origin) != Some(state.origin()) {
      state.sync_tooltip_tools(hwnd);
    }
    show(hwnd, state);
  } else {
    state.relayout();
    state.sync_tooltip_tools(hwnd);
    render(hwnd, state);
  }

  let anchor_changed = previous.as_ref().map(|p| p.anchor)
    != state.frame.as_ref().map(|f| f.anchor);

  if restack || anchor_changed || !was_visible {
    restack_behind(hwnd, state);
  }

  if !was_visible {
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
  }
}

/// Puts the bar directly behind its anchor and the WM's overlays of it,
/// unless it is already there.
///
/// Going behind the overlays rather than between them and the window
/// keeps them settled, so they don't restack in turn.
///
/// The walk past them stays in `anchor`'s band: inserting after a normal
/// window drops a topmost one out of its band, and other windows'
/// overlays can sit right below a topmost anchor, at the top of the normal
/// band.
///
/// Windows can silently ignore the move, which is logged along with the
/// windows around the bar.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn restack_behind(hwnd: HWND, state: &mut BarState) {
  let Some(anchor) = state.frame.as_ref().map(|frame| HWND(frame.anchor))
  else {
    return;
  };

  window_class::match_z_band(hwnd, anchor);
  let is_topmost = window_class::is_topmost(anchor);
  let target = window_class::insert_after_point(anchor);

  let mut prev = GetWindow(hwnd, GW_HWNDPREV);
  for _ in 0..MAX_OVERLAY_WALK {
    if prev == target {
      state.is_misplaced = false;
      return;
    }
    if !OverlayKind::is_overlay(prev) {
      break;
    }
    prev = GetWindow(prev, GW_HWNDPREV);
  }

  let mut insert_after = target;
  for _ in 0..MAX_OVERLAY_WALK {
    let next = GetWindow(insert_after, GW_HWNDNEXT);
    if next == hwnd
      || !OverlayKind::is_overlay(next)
      || window_class::is_topmost(next) != is_topmost
    {
      break;
    }
    insert_after = next;
  }

  let result = SetWindowPos(
    hwnd,
    insert_after,
    0,
    0,
    0,
    0,
    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING,
  );

  let is_landed = result.is_ok()
    && GetWindow(hwnd, GW_HWNDPREV) == insert_after
    && window_class::is_topmost(hwnd) == is_topmost;

  if !is_landed && !state.is_misplaced {
    tracing::warn!(
      "Tab bar didn't stay behind {}, after {} (SetWindowPos: \
       {result:?}):\n{}",
      window_class::describe(anchor),
      window_class::describe(insert_after),
      window_class::describe_z_order_around(hwnd, Z_ORDER_LOG_DEPTH),
    );
  }

  state.is_misplaced = !is_landed;
}

/// Handles a left-button release: a click, the end of a drag, or a close
/// button press.
///
/// A drag only ever reorders tabs, wherever it ends: a stack is moved as
/// one window, so its tabs can't be dragged out of it.
fn finish_left_click(state: &mut BarState, cursor: (i32, i32)) {
  let (x, y) = state.to_layout(cursor);
  let pressed_close = state.pressed_close.take();
  let hit = state
    .layout
    .hit_test(x, y, |index| state.is_close_visible(index));

  if let Some(index) = pressed_close {
    if hit == TabHit::Close(index) {
      (state.on_action)(TabAction::Close(index));
    }
    return;
  }

  let Some(drag) = state.drag.take() else {
    return;
  };

  if !drag.is_moving {
    (state.on_action)(TabAction::Activate(drag.index));
    return;
  }

  let to = state.layout.drop_index(x);
  if to != drag.index {
    (state.on_action)(TabAction::Move {
      from: drag.index,
      to,
    });
  }
}

/// Shows the context menu of tab `index` at the cursor.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn show_context_menu(hwnd: HWND, state: &BarState, index: usize) {
  let Ok(menu) = CreatePopupMenu() else {
    return;
  };

  let _ = AppendMenuW(menu, MF_STRING, MENU_CLOSE, w!("Close"));
  let _ = AppendMenuW(menu, MF_STRING, MENU_FLOAT, w!("Float window"));
  let _ =
    AppendMenuW(menu, MF_STRING, MENU_DETACH, w!("Remove from stack"));

  let mut cursor = POINT::default();
  let _ = GetCursorPos(&raw mut cursor);

  // Required for the menu to close when clicking elsewhere.
  let _ = SetForegroundWindow(hwnd);

  let command = TrackPopupMenu(
    menu,
    TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
    cursor.x,
    cursor.y,
    0,
    hwnd,
    None,
  );

  let _ = DestroyMenu(menu);

  match usize::try_from(command.0).unwrap_or(0) {
    MENU_CLOSE => (state.on_action)(TabAction::Close(index)),
    MENU_DETACH => (state.on_action)(TabAction::Detach(index)),
    MENU_FLOAT => (state.on_action)(TabAction::Float(index)),
    _ => {}
  }
}

/// Tracks hover, or the tab being dragged.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn on_mouse_move(
  hwnd: HWND,
  state: &mut BarState,
  cursor: (i32, i32),
) {
  let position = state.to_layout(cursor);

  if !state.is_tracking_leave {
    let mut track = TRACKMOUSEEVENT {
      cbSize: u32::try_from(std::mem::size_of::<TRACKMOUSEEVENT>())
        .unwrap_or_default(),
      dwFlags: TME_LEAVE,
      hwndTrack: hwnd,
      dwHoverTime: 0,
    };
    state.is_tracking_leave = TrackMouseEvent(&raw mut track).is_ok();
  }

  if let Some(drag) = &mut state.drag {
    drag.current = position;
    let threshold =
      (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG));
    drag.is_moving |= (position.0 - drag.start.0).abs() > threshold.0
      || (position.1 - drag.start.1).abs() > threshold.1;

    if drag.is_moving {
      // Posted, since a sent message would come back to this window as a
      // notification while its state is borrowed.
      let _ = PostMessageW(state.tooltip, TTM_POP, WPARAM(0), LPARAM(0));
      render(hwnd, state);
    }
    return;
  }

  let hover = state.layout.hit_test(position.0, position.1, |_| true);
  if hover != state.hover {
    state.hover = hover;
    render(hwnd, state);
  }
}

/// Starts a click or drag on a tab, or a press on a close button.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn on_left_button_down(
  hwnd: HWND,
  state: &mut BarState,
  cursor: (i32, i32),
) {
  let position = state.to_layout(cursor);
  let hit = state.layout.hit_test(position.0, position.1, |index| {
    state.is_close_visible(index)
  });

  match hit {
    TabHit::Close(index) => state.pressed_close = Some(index),
    TabHit::Tab(index) => {
      state.drag = Some(Drag {
        index,
        start: position,
        current: position,
        is_moving: false,
      });
      SetCapture(hwnd);
    }
    TabHit::Empty => {}
  }
}

/// Frees the bar's state as its window is destroyed.
///
/// # Safety
///
/// `state_ptr` must be the state allocated in `create`, freed only here.
unsafe fn on_destroy(hwnd: HWND, state_ptr: *mut BarState) {
  // Cleared first, so no stray message reaches freed state.
  SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);

  let state = Box::from_raw(state_ptr);
  if let Some(frame) = &state.frame {
    for tab in &frame.tabs {
      window_icons::invalidate(tab.hwnd);
    }
  }

  if state.tooltip.0 != 0 {
    let _ = DestroyWindow(state.tooltip);
  }
}

/// Closes a tab on a middle click, or shows its menu on a right click.
///
/// # Safety
///
/// `hwnd` must be the bar's window, called on its thread.
unsafe fn on_tab_button_up(
  hwnd: HWND,
  state: &BarState,
  msg: u32,
  cursor: (i32, i32),
) {
  let (x, y) = state.to_layout(cursor);
  let (TabHit::Tab(index) | TabHit::Close(index)) =
    state.layout.hit_test(x, y, |_| true)
  else {
    return;
  };

  if msg == WM_MBUTTONUP {
    (state.on_action)(TabAction::Close(index));
  } else {
    show_context_menu(hwnd, state, index);
  }
}

/// Window procedure of tab bars.
unsafe extern "system" fn wnd_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  if msg == WM_CREATE {
    let create = &*(lparam.0 as *const CREATESTRUCTW);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    return LRESULT(0);
  }

  let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut BarState;
  if state_ptr.is_null() {
    return DefWindowProcW(hwnd, msg, wparam, lparam);
  }

  // The tooltip sends notifications from within the bar's own calls to
  // it, while the state is borrowed, so they are handled before the state
  // is borrowed here. Only `TTN_GETDISPINFOW` reads the state, and it only
  // comes from the tooltip's own timer, never from within such a call.
  if msg == WM_NOTIFY {
    // SAFETY: `WM_NOTIFY` comes with an `NMHDR`.
    let header = &*(lparam.0 as *const NMHDR);

    if header.code == TTN_GETDISPINFOW {
      // SAFETY: The state lives until `WM_DESTROY` and isn't borrowed
      // during this notification (see above). `TTN_GETDISPINFOW` comes
      // with an `NMTTDISPINFOW`.
      let state = &mut *state_ptr;
      if header.hwndFrom == state.tooltip {
        state.fill_tooltip(&mut *(lparam.0 as *mut NMTTDISPINFOW));
      }
    }

    return LRESULT(0);
  }

  // SAFETY: The state lives until `WM_DESTROY` and is only touched on
  // this thread.
  let state = &mut *state_ptr;

  match msg {
    WM_UPDATE_TABS => {
      // SAFETY: Posted by `update` with an owned, leaked `TabFrame`.
      let frame = Box::from_raw(wparam.0 as *mut TabFrame);
      apply_frame(hwnd, state, *frame, lparam.0 != 0);
      LRESULT(0)
    }
    WM_HIDE_TABS => {
      state.frame = None;
      state.picture = None;
      state.drag = None;
      state.hover = TabHit::Empty;
      ShowWindow(hwnd, SW_HIDE);
      LRESULT(0)
    }
    WM_ICON_READY => {
      render(hwnd, state);
      LRESULT(0)
    }
    WM_RESTACK_TABS => {
      restack_behind(hwnd, state);
      LRESULT(0)
    }
    WM_MOUSEACTIVATE => {
      LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or_default())
    }
    WM_MOUSEMOVE => {
      on_mouse_move(hwnd, state, mouse_position(lparam));
      LRESULT(0)
    }
    WM_MOUSELEAVE => {
      state.is_tracking_leave = false;
      if state.hover != TabHit::Empty && state.drag.is_none() {
        state.hover = TabHit::Empty;
        render(hwnd, state);
      }
      LRESULT(0)
    }
    WM_LBUTTONDOWN => {
      on_left_button_down(hwnd, state, mouse_position(lparam));
      LRESULT(0)
    }
    WM_LBUTTONUP => {
      let had_drag = state.drag.is_some();
      finish_left_click(state, mouse_position(lparam));
      if had_drag {
        let _ = ReleaseCapture();
      }
      render(hwnd, state);
      LRESULT(0)
    }
    WM_CAPTURECHANGED => {
      if state.drag.take().is_some() {
        render(hwnd, state);
      }
      LRESULT(0)
    }
    WM_MBUTTONUP | WM_RBUTTONUP => {
      on_tab_button_up(hwnd, state, msg, mouse_position(lparam));
      LRESULT(0)
    }
    WM_MOUSEWHEEL => {
      // The high word of `wparam` is the signed wheel delta.
      #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap
      )]
      let delta = (wparam.0 >> 16) as u16 as i16;
      (state.on_action)(TabAction::Cycle { prev: delta > 0 });
      LRESULT(0)
    }
    WM_CLOSE => {
      let _ = DestroyWindow(hwnd);
      LRESULT(0)
    }
    WM_DESTROY => {
      on_destroy(hwnd, state_ptr);
      LRESULT(0)
    }
    _ => DefWindowProcW(hwnd, msg, wparam, lparam),
  }
}
