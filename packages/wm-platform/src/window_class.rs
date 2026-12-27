use std::sync::OnceLock;

use windows::{
  core::{w, PCWSTR},
  Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
    UI::WindowsAndMessaging::{
      BeginDeferWindowPos, CreateWindowExW, DefWindowProcW,
      DeferWindowPos, EndDeferWindowPos, GetClassNameW, GetWindow,
      GetWindowLongPtrW, GetWindowRect, IsWindow, IsWindowVisible,
      LoadCursorW, RegisterClassW, SetWindowPos, GWL_EXSTYLE,
      GW_HWNDFIRST, GW_HWNDNEXT, GW_HWNDPREV, GW_OWNER, HDWP,
      HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW,
      SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
      SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, WINDOW_EX_STYLE,
      WNDCLASSW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    },
  },
};

use crate::{companion, overlays::window::OverlayKind, Rect};

/// Most windows of the WM's own [`keep_behind`] walks past below an
/// anchor: its backdrop, border and tab bar, with room to spare.
const MAX_CHROME_WALK: usize = 8;

/// Creates a hidden popup of the registered class `class_name` at `rect`,
/// with no owner, menu or creation data. Errors call it a `label` window.
pub(crate) fn create_popup(
  class_name: PCWSTR,
  ex_style: WINDOW_EX_STYLE,
  rect: &Rect,
  label: &str,
) -> crate::Result<HWND> {
  create_owned_popup(class_name, ex_style, rect, None, label)
}

/// Creates a hidden popup as [`create_popup`] does, owned by `owner` if
/// given, which keeps it above `owner` however that is raised.
pub(crate) fn create_owned_popup(
  class_name: PCWSTR,
  ex_style: WINDOW_EX_STYLE,
  rect: &Rect,
  owner: Option<HWND>,
  label: &str,
) -> crate::Result<HWND> {
  // SAFETY: `class_name` is a static, null-terminated literal; creation
  // with a class that isn't registered fails, as does one with a stale
  // `owner`, which is checked below.
  let hwnd = unsafe {
    CreateWindowExW(
      ex_style,
      class_name,
      w!(""),
      WS_POPUP,
      rect.x(),
      rect.y(),
      rect.width(),
      rect.height(),
      owner.unwrap_or_default(),
      None,
      None,
      None,
    )
  };

  if hwnd.0 == 0 {
    return Err(crate::Error::Platform(format!(
      "Failed to create {label} window."
    )));
  }

  Ok(hwnd)
}

/// Registers a window class with `wnd_proc` and `class_name`, exactly once
/// per process for the given `registered` cell.
///
/// Shared by every window the WM creates of its own: overlays, the
/// overview and its pictures, and tab bars. Their cursor is the arrow,
/// which windows that show another set it on `WM_SETCURSOR`.
pub(crate) fn ensure_class_registered(
  registered: &OnceLock<()>,
  class_name: PCWSTR,
  wnd_proc: unsafe extern "system" fn(
    HWND,
    u32,
    WPARAM,
    LPARAM,
  ) -> LRESULT,
) {
  registered.get_or_init(|| {
    let wnd_class = WNDCLASSW {
      lpszClassName: class_name,
      lpfnWndProc: Some(wnd_proc),
      // SAFETY: `IDC_ARROW` is a system cursor.
      hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
      // Null background brush: composition, DWM thumbnails or layered
      // bitmaps paint the client area; GDI never touches it.
      ..Default::default()
    };

    // SAFETY: `wnd_class` is a properly initialized `WNDCLASSW` with a
    // static class name and a valid window procedure.
    unsafe { RegisterClassW(&raw const wnd_class) };
  });
}

/// Default window procedure: forwards every message to `DefWindowProcW`,
/// except close requests, which are ignored.
///
/// Shared by overlay window classes with no custom message handling --
/// their visuals are painted entirely by DWM/`Windows.UI.Composition`, so
/// the window itself never needs to handle `WM_PAINT` or anything else.
pub(crate) unsafe extern "system" fn default_wnd_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  if is_close_request(msg, wparam) {
    return LRESULT(0);
  }

  // SAFETY: All parameters are forwarded unchanged.
  unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Whether `msg` asks the window to close.
///
/// The WM's own windows are only ever destroyed by the WM. Left to
/// `DefWindowProcW`, a close sent by another app (e.g. a "close all
/// windows" tool) would destroy an overlay the WM still tracks.
pub(crate) fn is_close_request(msg: u32, wparam: WPARAM) -> bool {
  use windows::Win32::UI::WindowsAndMessaging::{
    SC_CLOSE, WM_CLOSE, WM_SYSCOMMAND,
  };

  // The low four bits of an `SC_*` command are used by the system.
  msg == WM_CLOSE
    || (msg == WM_SYSCOMMAND && (wparam.0 & 0xFFF0) == SC_CLOSE as usize)
}

/// `hwnd`'s window rect, which includes its invisible resize borders,
/// and its visible frame (DWM's extended frame bounds), on screen.
pub(crate) fn bounds_and_frame(hwnd: HWND) -> Option<(RECT, RECT)> {
  let mut bounds = RECT::default();
  let mut frame = RECT::default();

  // SAFETY: Both rects outlive the calls and match the queried sizes; a
  // stale handle just makes them fail.
  unsafe {
    GetWindowRect(hwnd, &raw mut bounds).ok()?;
    DwmGetWindowAttribute(
      hwnd,
      DWMWA_EXTENDED_FRAME_BOUNDS,
      std::ptr::from_mut(&mut frame).cast(),
      u32::try_from(std::mem::size_of::<RECT>()).ok()?,
    )
    .ok()?;
  }

  Some((bounds, frame))
}

/// Signed client coordinates packed into a mouse message's `LPARAM`.
pub(crate) fn mouse_position(lparam: LPARAM) -> (i32, i32) {
  #[allow(clippy::cast_possible_truncation)]
  let (x, y) = (lparam.0 as i16, (lparam.0 >> 16) as i16);
  (i32::from(x), i32::from(y))
}

/// Whether `hwnd` currently sits in the always-on-top band.
pub(crate) fn is_topmost(hwnd: HWND) -> bool {
  has_ex_style(hwnd, WS_EX_TOPMOST)
}

fn has_ex_style(hwnd: HWND, style: WINDOW_EX_STYLE) -> bool {
  // SAFETY: Only reads; a stale handle just returns 0.
  let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };

  #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
  let ex_style = ex_style as u32;

  ex_style & style.0 != 0
}

/// One `DeferWindowPos` transaction, which DWM applies as a single
/// window-state update.
///
/// Always ended, also after a failed entry or when dropped unended: its
/// `HDWP` is a USER object only `EndDeferWindowPos` releases, and
/// abandoning it, as `DeferWindowPos`'s documentation suggests, leaks it
/// for the life of the process. Ending a transaction after a failed entry
/// applies the entries accepted before it.
pub(crate) struct DeferredPositions {
  hdwp: Option<HDWP>,
}

impl DeferredPositions {
  /// Starts a transaction sized for `count` windows, or `None` when
  /// Windows can't allocate one.
  pub(crate) fn begin(count: usize) -> Option<Self> {
    let count = i32::try_from(count).unwrap_or(i32::MAX);

    // SAFETY: Takes no handles; the returned `HDWP` is owned by `Self`
    // and ended exactly once.
    let hdwp = unsafe { BeginDeferWindowPos(count) }.ok()?;

    Some(Self { hdwp: Some(hdwp) })
  }

  /// Adds a `SetWindowPos`-like move of `hwnd` to the transaction.
  ///
  /// Returns `false` once an entry fails, after which the transaction
  /// takes no more entries.
  pub(crate) fn defer(
    &mut self,
    hwnd: HWND,
    insert_after: HWND,
    rect: &Rect,
    flags: SET_WINDOW_POS_FLAGS,
  ) -> bool {
    let Some(hdwp) = self.hdwp else {
      return false;
    };

    // SAFETY: `hdwp` is a live transaction; a stale `hwnd` only fails
    // the entry, which leaves `hdwp` valid to end.
    let next = unsafe {
      DeferWindowPos(
        hdwp,
        hwnd,
        insert_after,
        rect.x(),
        rect.y(),
        rect.width(),
        rect.height(),
        flags,
      )
    };

    if let Ok(next) = next {
      self.hdwp = Some(next);
      true
    } else {
      self.end_now();
      false
    }
  }

  /// Applies the transaction. Returns `false` if any entry failed or
  /// Windows rejected the transaction.
  pub(crate) fn end(mut self) -> bool {
    self.end_now()
  }

  fn end_now(&mut self) -> bool {
    // SAFETY: `hdwp` came from `BeginDeferWindowPos` or `DeferWindowPos`
    // and is taken, so it is ended only once.
    self
      .hdwp
      .take()
      .is_some_and(|hdwp| unsafe { EndDeferWindowPos(hdwp) }.is_ok())
  }
}

impl Drop for DeferredPositions {
  fn drop(&mut self) {
    self.end_now();
  }
}

/// Guard against a pathological z-order in [`insert_after_point`]; far
/// above any run of stray topmost windows seen in practice.
const MAX_INSERT_AFTER_WALK: usize = 512;

/// Insert-after handle that places a non-topmost window directly behind
/// `anchor`, or as close behind it as Windows allows.
///
/// Windows silently drops an insert-after for a non-topmost window when
/// the window right below the insert-after target is topmost --
/// `SetWindowPos` still reports success. Hidden windows flagged
/// `WS_EX_TOPMOST` (IME, tray and launcher helpers) routinely sit at the
/// bottom of the normal band, so the lowest managed window could never get
/// its overlays behind it, leaving its backdrop covering it. Inserting
/// after one of those topmost windows instead would pull the window into
/// the topmost band, so this walks past them to the first non-topmost
/// window not itself followed by a topmost one.
///
/// Returns `anchor` unchanged when it is topmost, or when nothing below it
/// is an acceptable target.
pub(crate) fn insert_after_point(anchor: HWND) -> HWND {
  if is_topmost(anchor) {
    return anchor;
  }

  let mut current = anchor;

  for _ in 0..MAX_INSERT_AFTER_WALK {
    let next = next_in_z_order(current);
    let is_next_topmost = next.0 != 0 && is_topmost(next);

    if !is_topmost(current) && !is_next_topmost {
      return current;
    }

    if next.0 == 0 {
      break;
    }

    current = next;
  }

  anchor
}

/// What a window above an anchor is to one kept in front of the anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Above {
  /// Drawn over the anchor as part of it, so to be in front of as well.
  Cover,
  /// Takes nothing from view, so may stay in between.
  Passed,
  /// Shows over the anchor, so belongs over the window in front of it
  /// too.
  Blocks,
}

/// Insert-after handle that places `window` directly in front of `anchor`,
/// in its always-on-top band already, or `None` if it is there.
///
/// In front of `anchor`'s companion (e.g. a recolored copy of it) as well.
/// Click-through windows of other apps may stay in between: one following
/// `anchor` itself, e.g. another border tool's, would be fought over.
pub(crate) fn insert_in_front_point(
  window: HWND,
  anchor: HWND,
) -> Option<HWND> {
  // SAFETY: Takes any handle.
  if !unsafe { IsWindow(anchor) }.as_bool() {
    // Fails the placement, as one behind a stale anchor does.
    return Some(anchor);
  }

  // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
  let prev_of = |hwnd| unsafe { GetWindow(HWND(hwnd), GW_HWNDPREV).0 };
  let base = base_to_front(window.0, anchor.0, prev_of, |above| {
    kind_above(HWND(above), anchor)
  })?;

  // Nothing above `base`: it tops its band, and so will `window`.
  let above = prev_of(base);
  Some(if above == 0 { HWND_TOP } else { HWND(above) })
}

/// The window `window` has to be put right above to be in front of
/// `anchor`, or `None` if it already is, past the windows `kind_of` lets
/// in between.
fn base_to_front(
  window: isize,
  anchor: isize,
  prev_of: impl Fn(isize) -> isize,
  kind_of: impl Fn(isize) -> Above,
) -> Option<isize> {
  let mut base = anchor;
  let mut is_in_front = false;
  let mut above = anchor;

  for _ in 0..MAX_INSERT_AFTER_WALK {
    above = prev_of(above);
    if above == 0 {
      break;
    }
    if above == window {
      is_in_front = true;
      continue;
    }
    match kind_of(above) {
      Above::Cover => {
        base = above;
        is_in_front = false;
      }
      Above::Passed => {}
      Above::Blocks => break,
    }
  }

  (!is_in_front).then_some(base)
}

/// What `above`, a window above `anchor`, is to one kept in front of
/// `anchor`.
fn kind_above(above: HWND, anchor: HWND) -> Above {
  // Whether it shows or not, as it may at any time.
  if companion::is_companion_of(above, anchor)
    || companion::cover::is_cover_of(above, anchor)
  {
    return Above::Cover;
  }

  // The WM's stand-ins and drop indicator are click-through as well, but
  // show over the windows they cross.
  let is_passed = !is_on_screen(above)
    || is_wm_chrome(above)
    || (has_ex_style(above, WS_EX_TRANSPARENT) && !is_wm_window(above));

  if is_passed {
    Above::Passed
  } else {
    Above::Blocks
  }
}

/// Which of `windows` are in front already of every other app's window on
/// screen in `area`, and, if `in_order`, stacked in the order given, front
/// to back.
///
/// Leaves out of it the always-on-top band and `raised`, a window about to
/// go on top of them all.
pub(crate) fn are_in_front(
  windows: &[HWND],
  in_order: bool,
  raised: Option<HWND>,
  area: &Rect,
) -> Vec<bool> {
  let Some(&first) = windows.first() else {
    return Vec::new();
  };

  // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
  let top = unsafe { GetWindow(first, GW_HWNDFIRST) };
  let top =
    std::iter::successors(Some(top), |hwnd| Some(next_in_z_order(*hwnd)))
      .take(MAX_DEPTH_WALK)
      .take_while(|hwnd| hwnd.0 != 0)
      .find(|hwnd| !is_topmost(*hwnd));

  let windows = windows.iter().map(|window| window.0).collect::<Vec<_>>();
  met_first(
    &windows,
    in_order,
    top.unwrap_or_default().0,
    |hwnd| next_in_z_order(HWND(hwnd)).0,
    |hwnd| {
      let hwnd = HWND(hwnd);
      raised == Some(hwnd) || !is_foreign_in(hwnd, area)
    },
  )
}

/// Which of `wanted` the z-order from `top` down meets before any other
/// window `is_passed` doesn't hold for, and, if `in_order`, before one of
/// them out of turn.
fn met_first(
  wanted: &[isize],
  in_order: bool,
  top: isize,
  next_of: impl Fn(isize) -> isize,
  is_passed: impl Fn(isize) -> bool,
) -> Vec<bool> {
  let mut is_met = vec![false; wanted.len()];
  let mut met = 0;
  let mut current = top;

  for _ in 0..MAX_DEPTH_WALK {
    if current == 0 || met == wanted.len() {
      break;
    }
    match wanted.iter().position(|window| *window == current) {
      Some(index) if in_order && index != met => break,
      Some(index) => {
        is_met[index] = true;
        met += 1;
      }
      None if is_passed(current) => {}
      None => break,
    }
    current = next_of(current);
  }

  is_met
}

/// Whether `hwnd` is another app's window on screen in `area`, and not a
/// companion, which goes with the window it is of.
fn is_foreign_in(hwnd: HWND, area: &Rect) -> bool {
  is_on_screen(hwnd)
    && !is_wm_window(hwnd)
    && !companion::is_companion(hwnd)
    && bounds_and_frame(hwnd).is_none_or(|(_, frame)| {
      area.intersection(&Rect::from(frame)).is_some()
    })
}

/// Whether `hwnd` is shown and not cloaked.
fn is_on_screen(hwnd: HWND) -> bool {
  // SAFETY: A stale handle just returns false.
  unsafe { IsWindowVisible(hwnd) }.as_bool()
    && !crate::platform_impl::NativeWindow::new(hwnd.0)
      .is_cloaked()
      .unwrap_or(false)
}

/// Whether `hwnd` is a window of the WM's own.
fn is_wm_window(hwnd: HWND) -> bool {
  let window = crate::platform_impl::NativeWindow::new(hwnd.0);
  window.process_id() == std::process::id()
}

/// Guard against an owner cycle in [`is_owned_by`]; far above any owner
/// chain seen in practice.
const MAX_OWNER_WALK: usize = 32;

/// Whether `owner` is `window`'s owner, or its owner's owner and so on.
///
/// Windows always keeps an owned window above its owners, so it can't be
/// placed behind one.
pub(crate) fn is_owned_by(window: HWND, owner: HWND) -> bool {
  // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
  owner_chain_contains(window.0, owner.0, |hwnd| unsafe {
    GetWindow(HWND(hwnd), GW_OWNER).0
  })
}

/// Whether `window` is directly behind `insert_after` in the z-order, past
/// the windows it owns: Windows keeps those right above their owner (an
/// app's hidden IME window, its open dialogs), so a window placed behind
/// `insert_after` never has it directly above it while it owns any.
pub(crate) fn is_directly_behind(
  window: HWND,
  insert_after: HWND,
) -> bool {
  // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
  directly_behind_past_owned(
    window.0,
    insert_after.0,
    |hwnd| unsafe { GetWindow(HWND(hwnd), GW_HWNDPREV).0 },
    |hwnd| unsafe { GetWindow(HWND(hwnd), GW_OWNER).0 },
  )
}

/// Whether the first window above `window` per `prev_of` that `window`
/// doesn't own per `owner_of` is `insert_after`, 0 meaning none.
fn directly_behind_past_owned(
  window: isize,
  insert_after: isize,
  prev_of: impl Fn(isize) -> isize,
  owner_of: impl Fn(isize) -> isize,
) -> bool {
  let mut above = window;
  for _ in 0..MAX_INSERT_AFTER_WALK {
    above = prev_of(above);
    if above == insert_after {
      return above != 0;
    }
    if above == 0 || !owner_chain_contains(above, window, &owner_of) {
      return false;
    }
  }

  false
}

/// Whether `window` is at the top of the always-on-top band, past the
/// windows that leave it there: those it owns, which Windows keeps above
/// it, its companion (e.g. a recolored copy of it) and its border, drawn
/// over it by design, and windows not on screen.
///
/// `HWND_TOPMOST` raises a window over all of those, its companion
/// included, so a window already on top must not be raised again.
pub(crate) fn is_on_top(window: HWND) -> bool {
  is_topmost(window)
    // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
    && on_top_past(
      window.0,
      |hwnd| unsafe { GetWindow(HWND(hwnd), GW_HWNDPREV).0 },
      |above| leaves_on_top(HWND(above), window),
    )
}

/// Whether `above`, a window above `window`, leaves it on top (see
/// [`is_on_top`]).
fn leaves_on_top(above: HWND, window: HWND) -> bool {
  !is_on_screen(above)
    || is_owned_by(above, window)
    || is_wm_chrome(above)
    || companion::is_companion_of(above, window)
}

/// Whether every window above `window` per `prev_of`, 0 meaning none, is
/// one `leaves_on_top` holds for.
fn on_top_past(
  window: isize,
  prev_of: impl Fn(isize) -> isize,
  leaves_on_top: impl Fn(isize) -> bool,
) -> bool {
  let mut above = window;
  for _ in 0..MAX_INSERT_AFTER_WALK {
    above = prev_of(above);
    if above == 0 {
      return true;
    }
    if !leaves_on_top(above) {
      return false;
    }
  }

  false
}

/// Whether `target` is among `window`'s owners as `owner_of` gives them,
/// 0 meaning no owner.
fn owner_chain_contains(
  window: isize,
  target: isize,
  owner_of: impl Fn(isize) -> isize,
) -> bool {
  if target == 0 {
    return false;
  }

  let mut current = window;
  for _ in 0..MAX_OWNER_WALK {
    current = owner_of(current);
    if current == 0 {
      return false;
    }
    if current == target {
      return true;
    }
  }

  false
}

/// Restacks `window` below `anchor` and the WM's overlays and tab bar
/// right behind it, unless it already is anywhere below `anchor`. Returns
/// whether it restacked it.
///
/// Never shows `window`, unlike `set_z_order`: it is for a window kept
/// hidden, e.g. a stack's background tab, so that once something else
/// shows it again, it shows behind `anchor`.
pub(crate) fn keep_behind(
  window: HWND,
  anchor: HWND,
) -> crate::Result<bool> {
  if companion::is_above(anchor, window) {
    return Ok(false);
  }

  let is_anchor_topmost = is_topmost(anchor);
  let mut insert_after = insert_after_point(anchor);
  for _ in 0..MAX_CHROME_WALK {
    let next = next_in_z_order(insert_after);
    if next.0 == 0
      || next == window
      || !is_wm_chrome(next)
      || is_topmost(next) != is_anchor_topmost
    {
      break;
    }
    insert_after = next;
  }

  // SAFETY: Both handles are valid or fail the call; the flags leave
  // position, size, visibility and activation untouched. Posted, so a
  // hung app doesn't block the WM.
  unsafe {
    SetWindowPos(
      window,
      insert_after,
      0,
      0,
      0,
      0,
      SWP_NOACTIVATE
        | SWP_NOMOVE
        | SWP_NOSIZE
        | SWP_NOSENDCHANGING
        | SWP_ASYNCWINDOWPOS,
    )
  }?;

  Ok(true)
}

/// The last of `window` and those of `followers`, e.g. its overlays, that
/// are lined up right behind it.
///
/// They are given rather than told by [`is_wm_chrome`], which would take
/// in the border of the window below where that is kept in front of it.
pub(crate) fn last_of_run(window: HWND, followers: &[HWND]) -> HWND {
  let mut last = window;
  for _ in followers {
    let next = next_in_z_order(last);
    if !followers.contains(&next) {
      break;
    }
    last = next;
  }

  last
}

/// Whether `hwnd` is a window the WM keeps next to another: a backdrop or
/// border overlay, or a stack's tab bar.
fn is_wm_chrome(hwnd: HWND) -> bool {
  if OverlayKind::is_overlay(hwnd) {
    return true;
  }

  let mut buf = [0u16; 32];
  // SAFETY: `buf` outlives the call; a stale `hwnd` just returns 0.
  let len = unsafe { GetClassNameW(hwnd, &mut buf) };
  let name = &buf[..usize::try_from(len).unwrap_or(0)];
  // SAFETY: `w!` yields a static, null-terminated literal.
  name == unsafe { w!("GlazeWM_TabBar").as_wide() }
}

/// Restacks `window` directly above `anchor`, in `anchor`'s always-on-top
/// band.
pub(crate) fn place_above(
  window: HWND,
  anchor: HWND,
) -> crate::Result<()> {
  match_z_band(window, anchor);

  // SAFETY: A stale `anchor` just makes `GetWindow` return `HWND(0)`.
  let above = unsafe { GetWindow(anchor, GW_HWNDPREV) };
  if above == window {
    return Ok(());
  }

  // Nothing above `anchor`: it tops its band, and so will `window`.
  let insert_after = if above.0 == 0 { HWND_TOP } else { above };

  // SAFETY: Both handles are valid or fail the call; the flags leave
  // position, size and activation untouched.
  unsafe {
    SetWindowPos(
      window,
      insert_after,
      0,
      0,
      0,
      0,
      SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_NOMOVE | SWP_NOSIZE,
    )
  }?;

  Ok(())
}

fn next_in_z_order(hwnd: HWND) -> HWND {
  // SAFETY: A stale `hwnd` just makes `GetWindow` return `HWND(0)`.
  unsafe { GetWindow(hwnd, GW_HWNDNEXT) }
}

/// Most windows [`z_depths`] walks past each way and [`are_in_front`]
/// down, bounding a walk of a z-order that changes under it.
const MAX_DEPTH_WALK: usize = 4096;

/// Each of `windows`' place in the z-order, in windows down from the first
/// (negative above it), or `None` for one not met within
/// [`MAX_DEPTH_WALK`] either way.
pub(crate) fn z_depths(windows: &[HWND]) -> Vec<Option<i64>> {
  let Some(&first) = windows.first() else {
    return Vec::new();
  };
  let mut depths = windows
    .iter()
    .map(|window| (*window == first).then_some(0))
    .collect::<Vec<_>>();

  for (direction, step) in [(GW_HWNDNEXT, 1), (GW_HWNDPREV, -1)] {
    let mut current = first;
    let mut depth = 0;
    for _ in 0..MAX_DEPTH_WALK {
      if depths.iter().all(Option::is_some) {
        return depths;
      }
      // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
      current = unsafe { GetWindow(current, direction) };
      if current.0 == 0 {
        break;
      }
      depth += step;
      for (window, slot) in windows.iter().zip(&mut depths) {
        if *window == current {
          *slot = Some(depth);
        }
      }
    }
  }
  depths
}

/// Puts `overlay` in the same always-on-top band as `anchor`, if it isn't
/// already.
///
/// Must run before an overlay is positioned behind its window, and is the
/// reason overlays are never anchored to `HWND_TOPMOST` directly. Windows
/// keeps topmost windows in a band above every other window, and it will
/// not leave a non-topmost window wedged between two topmost ones -- it
/// silently drops it below the whole band. Matching the band first is what
/// makes the subsequent "insert directly behind this exact `HWND`" call
/// stick.
///
/// The alternative, passing `HWND_TOPMOST` as the insert-after target,
/// moves the overlay to the *top* of that band -- above the very window it
/// is supposed to sit behind. With an opaque backdrop that reads as the
/// window disappearing and being replaced by its own backdrop.
pub(crate) fn match_z_band(overlay: HWND, anchor: HWND) {
  let wanted = is_topmost(anchor);

  if is_topmost(overlay) == wanted {
    return;
  }

  let band = if wanted { HWND_TOPMOST } else { HWND_NOTOPMOST };

  // SAFETY: Both handles are valid; the flags leave position, size and
  // activation untouched, so this only moves the window between bands.
  if let Err(err) = unsafe {
    SetWindowPos(
      overlay,
      band,
      0,
      0,
      0,
      0,
      SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_NOMOVE | SWP_NOSIZE,
    )
  } {
    tracing::warn!("Overlay topmost-band sync failed: {err}.");
  }
}

/// Restacks `window` at the top of the always-on-top band if `topmost`,
/// else at the top of the other windows, moving it between bands if need
/// be.
pub(crate) fn raise_to_top_of_band(
  window: HWND,
  topmost: bool,
) -> crate::Result<()> {
  // SAFETY: A stale `window` just fails the call; the flags leave
  // position, size and activation untouched.
  unsafe {
    SetWindowPos(
      window,
      top_of_band(topmost, is_topmost(window)),
      0,
      0,
      0,
      0,
      SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    )
  }?;

  Ok(())
}

/// Insert-after handle that tops the band `topmost` names, for a window
/// that `is_topmost` already or not. `HWND_TOP` keeps a window in its
/// band, and `HWND_NOTOPMOST` does nothing to a window already outside the
/// topmost one.
fn top_of_band(topmost: bool, is_topmost: bool) -> HWND {
  match (topmost, is_topmost) {
    (true, _) => HWND_TOPMOST,
    (false, true) => HWND_NOTOPMOST,
    (false, false) => HWND_TOP,
  }
}

/// Describes `hwnd` for z-order diagnostics: handle, class, band,
/// visibility and owner. Leaves out the title, which can hold private
/// data.
pub(crate) fn describe(hwnd: HWND) -> String {
  if hwnd.0 == 0 {
    return "none".to_string();
  }

  let mut class = [0u16; 64];
  // SAFETY: `class` outlives the call; a stale `hwnd` just returns 0.
  let len = unsafe { GetClassNameW(hwnd, &mut class) };
  let class = String::from_utf16_lossy(
    class
      .get(..usize::try_from(len).unwrap_or(0))
      .unwrap_or_default(),
  );

  // SAFETY: Read-only queries; a stale `hwnd` just returns defaults.
  let (is_visible, owner) = unsafe {
    (IsWindowVisible(hwnd).as_bool(), GetWindow(hwnd, GW_OWNER))
  };

  let band = if is_topmost(hwnd) { " topmost" } else { "" };
  let visibility = if is_visible { "" } else { " hidden" };
  let owner = if owner.0 == 0 {
    String::new()
  } else {
    format!(" owner={:#x}", owner.0)
  };

  format!("{:#x} {class}{band}{visibility}{owner}", hwnd.0)
}

/// Describes the `depth` windows above and below `hwnd` in z-order, top to
/// bottom, one per line, for diagnostics.
pub(crate) fn describe_z_order_around(hwnd: HWND, depth: usize) -> String {
  let walk = |direction| {
    std::iter::successors(Some(hwnd), move |current| {
      // SAFETY: A stale handle just makes `GetWindow` return `HWND(0)`.
      Some(unsafe { GetWindow(*current, direction) })
        .filter(|next| next.0 != 0)
    })
    .skip(1)
    .take(depth)
    .collect::<Vec<_>>()
  };

  let above = walk(GW_HWNDPREV);
  let below = walk(GW_HWNDNEXT);

  above
    .iter()
    .rev()
    .map(|window| format!("  {}", describe(*window)))
    .chain(std::iter::once(format!("> {}", describe(hwnd))))
    .chain(
      below
        .iter()
        .map(|window| format!("  {}", describe(*window))),
    )
    .collect::<Vec<_>>()
    .join("\n")
}

#[cfg(test)]
mod tests {
  use windows::Win32::UI::WindowsAndMessaging::{
    SC_CLOSE, SC_MINIMIZE, WM_CLOSE, WM_SETTINGCHANGE, WM_SYSCOMMAND,
  };

  use super::*;

  #[test]
  fn tops_the_wanted_band_from_either() {
    assert_eq!(top_of_band(true, false), HWND_TOPMOST);
    assert_eq!(top_of_band(true, true), HWND_TOPMOST);
    assert_eq!(top_of_band(false, true), HWND_NOTOPMOST);
    assert_eq!(top_of_band(false, false), HWND_TOP);
  }

  #[test]
  fn close_requests_are_recognized() {
    assert!(is_close_request(WM_CLOSE, WPARAM(0)));
    // The system may set the low four bits of an `SC_*` command.
    assert!(is_close_request(
      WM_SYSCOMMAND,
      WPARAM(SC_CLOSE as usize | 2)
    ));
    assert!(!is_close_request(
      WM_SYSCOMMAND,
      WPARAM(SC_MINIMIZE as usize)
    ));
    assert!(!is_close_request(WM_SETTINGCHANGE, WPARAM(0)));
  }

  /// Owners of a dialog (3) owned by a tool window (2) owned by a main
  /// window (1), and of a cycle (5 and 6 owning each other).
  fn owner_of(hwnd: isize) -> isize {
    match hwnd {
      3 => 2,
      2 => 1,
      5 => 6,
      6 => 5,
      _ => 0,
    }
  }

  #[test]
  fn finds_owners_up_the_chain() {
    assert!(owner_chain_contains(3, 2, owner_of));
    assert!(owner_chain_contains(3, 1, owner_of));
  }

  #[test]
  fn owned_windows_and_strangers_are_no_owners() {
    assert!(!owner_chain_contains(1, 3, owner_of));
    assert!(!owner_chain_contains(3, 4, owner_of));
    assert!(!owner_chain_contains(3, 3, owner_of));
    assert!(!owner_chain_contains(3, 0, owner_of));
  }

  #[test]
  fn an_owner_cycle_ends() {
    assert!(!owner_chain_contains(5, 7, owner_of));
  }

  /// A z-order, top first: 10, then 3 and 2 (owned by 1), then 1, then 11.
  fn prev_of(hwnd: isize) -> isize {
    match hwnd {
      3 => 10,
      2 => 3,
      1 => 2,
      11 => 1,
      _ => 0,
    }
  }

  #[test]
  fn a_window_is_behind_past_the_windows_it_owns() {
    assert!(directly_behind_past_owned(1, 10, prev_of, owner_of));
    assert!(directly_behind_past_owned(11, 1, prev_of, owner_of));
  }

  #[test]
  fn a_window_is_on_top_past_windows_leaving_it_there() {
    // 10, 3 and 2 leave 1 on top; 1 doesn't leave 11 there.
    assert!(on_top_past(1, prev_of, |above| above != 1));
    assert!(!on_top_past(11, prev_of, |above| above != 1));
    assert!(on_top_past(10, prev_of, |_| false));
  }

  /// Kinds of the windows above in the z-order 9 (blocks), 8 (passed), 7
  /// (cover), 6 and 5 (passed), 4, top first.
  fn kind_of(hwnd: isize) -> Above {
    match hwnd {
      7 => Above::Cover,
      5 | 6 | 8 => Above::Passed,
      _ => Above::Blocks,
    }
  }

  /// `base_to_front` for a ring of 4 in the z-order `windows`, top first.
  fn base_for(windows: &[isize], ring: isize) -> Option<isize> {
    base_to_front(
      ring,
      4,
      |hwnd| {
        let index = windows.iter().position(|window| *window == hwnd);
        index
          .and_then(|index| windows.get(index.checked_sub(1)?))
          .copied()
          .unwrap_or(0)
      },
      kind_of,
    )
  }

  #[test]
  fn a_ring_is_in_front_past_windows_that_may_stay_between() {
    assert_eq!(base_for(&[9, 1, 4], 1), None);
    assert_eq!(base_for(&[9, 1, 5, 6, 4], 1), None);
    assert_eq!(base_for(&[1, 8, 4], 1), None);
  }

  #[test]
  fn a_ring_behind_or_past_another_window_goes_right_above_its_own() {
    // Behind it, over a window above it, and nowhere near.
    assert_eq!(base_for(&[9, 4, 1], 1), Some(4));
    assert_eq!(base_for(&[1, 9, 5, 4], 1), Some(4));
    assert_eq!(base_for(&[4], 1), Some(4));
  }

  #[test]
  fn a_ring_goes_in_front_of_what_covers_its_window() {
    assert_eq!(base_for(&[9, 1, 7, 4], 1), None);
    assert_eq!(base_for(&[9, 7, 1, 4], 1), Some(7));
    assert_eq!(base_for(&[9, 7, 5, 4, 1], 1), Some(7));
  }

  /// `met_first` for windows 1, 2 and 3 in the z-order `windows`, top
  /// first, passing windows from 10 up.
  fn met_in(windows: &[isize], in_order: bool) -> Vec<bool> {
    met_first(
      &[1, 2, 3],
      in_order,
      windows.first().copied().unwrap_or(0),
      |hwnd| {
        let index = windows.iter().position(|window| *window == hwnd);
        index
          .and_then(|index| windows.get(index + 1))
          .copied()
          .unwrap_or(0)
      },
      |hwnd| hwnd >= 10,
    )
  }

  #[test]
  fn windows_are_in_front_short_of_another_app_s() {
    for in_order in [false, true] {
      assert_eq!(met_in(&[1, 2, 3, 9], in_order), [true; 3]);
      assert_eq!(met_in(&[11, 1, 10, 2, 12, 3], in_order), [true; 3]);
      // 9 is another app's window.
      assert_eq!(met_in(&[9, 1, 2, 3], in_order), [false; 3]);
      assert_eq!(met_in(&[1, 9, 2, 3], in_order), [true, false, false]);
      assert_eq!(met_in(&[1, 2], in_order), [true, true, false]);
      assert_eq!(met_in(&[], in_order), [false; 3]);
    }
  }

  #[test]
  fn windows_out_of_turn_are_in_front_unless_kept_in_order() {
    assert_eq!(met_in(&[1, 3, 2], false), [true; 3]);
    assert_eq!(met_in(&[1, 3, 2], true), [true, false, false]);
    assert_eq!(met_in(&[2, 1, 3], true), [false; 3]);
  }

  #[test]
  fn other_windows_in_between_count() {
    // 1 isn't owned by 11, nor 10 by 2.
    assert!(!directly_behind_past_owned(11, 10, prev_of, owner_of));
    assert!(!directly_behind_past_owned(2, 11, prev_of, owner_of));
    assert!(!directly_behind_past_owned(10, 0, prev_of, owner_of));
  }
}
