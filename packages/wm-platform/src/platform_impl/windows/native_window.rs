use std::{
  collections::HashSet,
  sync::{LazyLock, Mutex},
  time::Duration,
};

use tokio::task;
use tracing::warn;
use windows::{
  core::PWSTR,
  Win32::{
    Foundation::{
      CloseHandle, BOOL, HANDLE, HWND, LPARAM, POINT, RECT,
      TYPE_E_ELEMENTNOTFOUND, WPARAM,
    },
    Graphics::Dwm::{
      DwmGetColorizationColor, DwmGetWindowAttribute,
      DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAKED,
      DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_EXTENDED_FRAME_BOUNDS,
      DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
      DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
    },
    Security::{
      GetTokenInformation, TokenElevation, TokenUIAccess,
      TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
    },
    System::Threading::{
      GetCurrentProcess, OpenProcess, OpenProcessToken,
      QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
      PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{
      Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
        KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, MOUSEINPUT, VIRTUAL_KEY, VK_APPS, VK_DELETE,
        VK_DIVIDE, VK_DOWN, VK_END, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN,
        VK_NEXT, VK_NUMLOCK, VK_PRIOR, VK_RCONTROL, VK_RIGHT, VK_RMENU,
        VK_RWIN, VK_UP,
      },
      WindowsAndMessaging::{
        EnumWindows, FlashWindowEx, GetAncestor, GetClassNameW,
        GetDesktopWindow, GetForegroundWindow, GetGUIThreadInfo,
        GetLayeredWindowAttributes, GetShellWindow, GetSystemMetrics,
        GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
        IsZoomed, SendMessageTimeoutW, SendNotifyMessageW,
        SetForegroundWindow, SetLayeredWindowAttributes,
        SetWindowLongPtrW, SetWindowPlacement, SetWindowPos,
        ShowWindowAsync, WindowFromPoint, FLASHWINFO, FLASHW_STOP,
        GA_PARENT, GA_ROOT, GUITHREADINFO, GUI_INMENUMODE, GUI_INMOVESIZE,
        GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, GWL_EXSTYLE, GWL_STYLE,
        GW_OWNER, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
        LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY,
        MINMAXINFO, SET_WINDOW_POS_FLAGS, SMTO_ABORTIFHUNG, SMTO_BLOCK,
        SM_CXMAXIMIZED, SM_CXMAXTRACK, SM_CXMINTRACK, SM_CXSCREEN,
        SM_CYMAXIMIZED, SM_CYMAXTRACK, SM_CYMINTRACK, SWP_ASYNCWINDOWPOS,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER,
        SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
        SW_SHOWNA, WINDOWPLACEMENT, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_CLOSE, WM_GETMINMAXINFO, WPF_ASYNCWINDOWPLACEMENT, WS_DLGFRAME,
        WS_EX_LAYERED, WS_EX_TOPMOST, WS_THICKFRAME,
      },
    },
  },
};

use super::{
  com::{ComInit, IApplicationView, COM_INIT},
  SENT_KEY_MARKER,
};
use crate::{
  discard_bits_if_resized, size_to_content, window_class, Color,
  CornerStyle, Delta, Dispatcher, Key, KeyCode, LengthValue, OpacityValue,
  Point, Rect, RectDelta, WindowId, WindowZOrder,
};

/// Magic number used to identify programmatic mouse inputs from our own
/// process.
pub(crate) const FOREGROUND_INPUT_IDENTIFIER: u32 = 6379;

/// How long an app gets to answer `WM_GETMINMAXINFO`. Short, as the WM
/// waits on it: an app answers at once unless busy, and is asked again
/// should it refuse the width it gets.
const MIN_SIZE_TIMEOUT_MS: u32 = 20;

/// Platform-specific implementation of [`NativeWindow`].
#[derive(Clone, Debug)]
pub(crate) struct NativeWindow {
  pub(crate) handle: isize,
}

impl NativeWindow {
  /// Creates an instance of `NativeWindow`.
  #[must_use]
  pub(crate) fn new(handle: isize) -> Self {
    Self { handle }
  }

  /// Implements [`NativeWindow::id`].
  #[must_use]
  pub(crate) fn id(&self) -> WindowId {
    WindowId(self.handle)
  }

  /// Implements [`NativeWindow::title`].
  pub(crate) fn title(&self) -> String {
    let mut text: [u16; 512] = [0; 512];
    let length = unsafe { GetWindowTextW(self.hwnd(), &mut text) };

    #[allow(clippy::cast_sign_loss)]
    String::from_utf16_lossy(&text[..length as usize])
  }

  /// Implements [`NativeWindow::process_name`].
  pub(crate) fn process_name(&self) -> crate::Result<String> {
    let mut process_id = 0u32;
    unsafe {
      GetWindowThreadProcessId(self.hwnd(), Some(&raw mut process_id));
    }

    let process_handle = unsafe {
      OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)
    }?;

    let mut buffer = [0u16; 256];
    let mut length = u32::try_from(buffer.len())?;

    unsafe {
      let query_res = QueryFullProcessImageNameW(
        process_handle,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &raw mut length,
      );

      // Always close the process handle regardless of the query result.
      CloseHandle(process_handle)?;

      query_res
    }?;

    let exe_path = String::from_utf16_lossy(&buffer[..length as usize]);

    exe_path
      .split('\\')
      .next_back()
      .map(|file_name| {
        file_name.split('.').next().unwrap_or(file_name).to_string()
      })
      .ok_or_else(|| {
        crate::Error::Platform("Failed to parse process name.".to_string())
      })
  }

  /// Implements [`crate::NativeWindow::is_out_of_reach`].
  pub(crate) fn is_out_of_reach(&self) -> bool {
    static WM_HAS_REACH: LazyLock<bool> = LazyLock::new(|| {
      // SAFETY: No preconditions; the pseudo handle needs no closing.
      let process = unsafe { GetCurrentProcess() };
      token_flag(process, TokenElevation) == Some(true)
        || token_flag(process, TokenUIAccess) == Some(true)
    });

    if *WM_HAS_REACH {
      return false;
    }

    let mut process_id = 0u32;
    // SAFETY: `process_id` outlives the call.
    unsafe {
      GetWindowThreadProcessId(self.hwnd(), Some(&raw mut process_id));
    }

    // SAFETY: No preconditions.
    let Ok(process) = (unsafe {
      OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)
    }) else {
      return true;
    };

    let is_elevated = token_flag(process, TokenElevation);

    // SAFETY: `process` was opened above.
    let _ = unsafe { CloseHandle(process) };

    // A token the WM may not even query is of a process above it.
    is_elevated != Some(false)
  }

  /// Implements [`NativeWindow::frame`].
  pub(crate) fn frame(&self) -> crate::Result<Rect> {
    let mut rect = RECT::default();

    let dwm_res = unsafe {
      #[allow(clippy::cast_possible_truncation)]
      DwmGetWindowAttribute(
        self.hwnd(),
        DWMWA_EXTENDED_FRAME_BOUNDS,
        std::ptr::from_mut(&mut rect).cast(),
        std::mem::size_of::<RECT>() as u32,
      )
    };

    if let Ok(()) = dwm_res {
      Ok(Rect::from_ltrb(
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
      ))
    } else {
      // Routine for a window being destroyed, which the fallback then
      // fails for too.
      tracing::debug!(
        "Failed to get window's frame position. Falling back to border \
         position."
      );
      self.frame_with_shadows()
    }
  }

  /// Implements [`NativeWindow::position`].
  pub(crate) fn position(&self) -> crate::Result<(f64, f64)> {
    let frame = self.frame()?;
    Ok((f64::from(frame.left), f64::from(frame.top)))
  }

  /// Implements [`NativeWindow::size`].
  pub(crate) fn size(&self) -> crate::Result<(f64, f64)> {
    let frame = self.frame()?;
    Ok((f64::from(frame.width()), f64::from(frame.height())))
  }

  /// Implements [`NativeWindow::is_valid`].
  pub(crate) fn is_valid(&self) -> bool {
    unsafe { IsWindow(self.hwnd()) }.as_bool()
  }

  /// Implements [`NativeWindow::is_visible`].
  pub(crate) fn is_visible(&self) -> bool {
    let is_visible = unsafe { IsWindowVisible(self.hwnd()) }.as_bool();

    // A failed cloak query (e.g. no DWM, as under Wine) is taken as not
    // cloaked rather than hiding every window.
    is_visible && !self.is_cloaked().unwrap_or(false)
  }

  /// Implements [`NativeWindow::is_minimized`].
  pub(crate) fn is_minimized(&self) -> bool {
    unsafe { IsIconic(self.hwnd()) }.as_bool()
  }

  /// Implements [`NativeWindow::is_maximized`].
  pub(crate) fn is_maximized(&self) -> bool {
    unsafe { IsZoomed(self.hwnd()) }.as_bool()
  }

  /// Implements [`NativeWindow::is_resizable`].
  pub(crate) fn is_resizable(&self) -> bool {
    self.has_window_style(WS_THICKFRAME)
  }

  /// Implements [`NativeWindow::is_desktop_window`].
  pub(crate) fn is_desktop_window(&self) -> bool {
    *self == desktop_window()
  }

  /// Implements [`NativeWindow::set_frame`].
  pub(crate) fn set_frame(&self, rect: &Rect) -> crate::Result<()> {
    let current = self.frame_with_shadows().ok();

    unsafe {
      SetWindowPos(
        self.hwnd(),
        HWND_NOTOPMOST,
        rect.x(),
        rect.y(),
        rect.width(),
        rect.height(),
        SWP_NOACTIVATE
          | SWP_NOZORDER
          | SWP_NOSENDCHANGING
          | SWP_ASYNCWINDOWPOS
          | SWP_FRAMECHANGED
          | discard_bits_if_resized(current.as_ref(), rect),
      )
    }?;

    Ok(())
  }

  /// Implements [`NativeWindow::resize`].
  pub(crate) fn resize(
    &self,
    width: i32,
    height: i32,
  ) -> crate::Result<()> {
    unsafe {
      SetWindowPos(
        self.hwnd(),
        HWND_NOTOPMOST,
        0,
        0,
        width,
        height,
        // The old pixels are at the old size; see
        // `discard_bits_if_resized`.
        SWP_NOACTIVATE
          | SWP_NOZORDER
          | SWP_NOMOVE
          | SWP_NOCOPYBITS
          | SWP_NOSENDCHANGING
          | SWP_ASYNCWINDOWPOS
          | SWP_FRAMECHANGED,
      )
    }?;

    Ok(())
  }

  /// Implements [`NativeWindow::reposition`].
  pub(crate) fn reposition(&self, x: i32, y: i32) -> crate::Result<()> {
    unsafe {
      SetWindowPos(
        self.hwnd(),
        HWND_NOTOPMOST,
        x,
        y,
        0,
        0,
        SWP_NOACTIVATE
          | SWP_NOZORDER
          | SWP_NOSIZE
          | SWP_NOSENDCHANGING
          | SWP_ASYNCWINDOWPOS
          | SWP_FRAMECHANGED,
      )
    }?;

    Ok(())
  }

  /// Implements [`NativeWindow::minimize`].
  pub(crate) fn minimize(&self) -> crate::Result<()> {
    unsafe { ShowWindowAsync(self.hwnd(), SW_MINIMIZE).ok() }?;
    Ok(())
  }

  /// Implements [`NativeWindow::maximize`].
  pub(crate) fn maximize(&self) -> crate::Result<()> {
    unsafe { ShowWindowAsync(self.hwnd(), SW_MAXIMIZE).ok() }?;
    Ok(())
  }

  /// Implements [`NativeWindow::focus`].
  pub(crate) fn focus(&self) -> crate::Result<()> {
    send_foreground_input();

    // Set as the foreground window.
    unsafe { SetForegroundWindow(self.hwnd()) }.ok()?;

    Ok(())
  }

  /// Implements [`NativeWindow::close`].
  pub(crate) fn close(&self) -> crate::Result<()> {
    unsafe { SendNotifyMessageW(self.hwnd(), WM_CLOSE, None, None) }?;
    Ok(())
  }

  /// Implements [`crate::NativeWindow::hwnd`].
  pub(crate) fn hwnd(&self) -> HWND {
    HWND(self.handle)
  }

  /// Implements [`crate::NativeWindow::class_name`].
  pub(crate) fn class_name(&self) -> crate::Result<String> {
    let mut buffer = [0u16; 256];
    let result = unsafe { GetClassNameW(self.hwnd(), &mut buffer) };

    if result == 0 {
      return Err(windows::core::Error::from_win32().into());
    }

    #[allow(clippy::cast_sign_loss)]
    let class_name = String::from_utf16_lossy(&buffer[..result as usize]);
    Ok(class_name)
  }

  /// Implements [`crate::NativeWindow::frame_with_shadows`].
  pub(crate) fn frame_with_shadows(&self) -> crate::Result<Rect> {
    let mut rect = RECT::default();

    unsafe {
      GetWindowRect(self.hwnd(), std::ptr::from_mut(&mut rect).cast())
    }?;

    Ok(Rect::from_ltrb(
      rect.left,
      rect.top,
      rect.right,
      rect.bottom,
    ))
  }

  /// Implements [`crate::NativeWindow::shadow_borders`].
  // TODO: Return tuple of (left, top, right, bottom) instead of
  // `RectDelta`.
  pub(crate) fn shadow_borders(&self) -> crate::Result<RectDelta> {
    let border_pos = self.frame_with_shadows()?;
    let frame_pos = self.frame()?;

    Ok(RectDelta::new(
      LengthValue::from_px(frame_pos.left - border_pos.left),
      LengthValue::from_px(frame_pos.top - border_pos.top),
      LengthValue::from_px(border_pos.right - frame_pos.right),
      LengthValue::from_px(border_pos.bottom - frame_pos.bottom),
    ))
  }

  /// Implements [`crate::NativeWindow::min_window_size`].
  pub(crate) fn min_window_size(&self) -> Option<(i32, i32)> {
    self.size_limits(MIN_SIZE_TIMEOUT_MS).map(|(min, _)| min)
  }

  /// Smallest and largest tracking size the window's app allows, as it
  /// answers `WM_GETMINMAXINFO` within `timeout_ms`.
  ///
  /// Asked with the defaults the system fills in before it sends the
  /// message itself: an app may keep what it is handed, as WPF's `Window`
  /// does (`WmGetMinMaxInfo`), which then lays out no larger than the
  /// maximum. Sent zeroed, a WPF window took 0x0 for its maximum and
  /// shrank its content to its minimum on every later resize, until the
  /// system's own message (a resize by its border) put it right.
  pub(crate) fn size_limits(
    &self,
    timeout_ms: u32,
  ) -> Option<((i32, i32), (i32, i32))> {
    let mut info = default_min_max_info();
    let mut result = 0usize;

    // SAFETY: `info` outlives the call, and the system copies it to and
    // from the window's process. A hung or slow app makes the call fail
    // after `timeout_ms` instead of blocking.
    let answered = unsafe {
      SendMessageTimeoutW(
        self.hwnd(),
        WM_GETMINMAXINFO,
        WPARAM(0),
        LPARAM(std::ptr::from_mut(&mut info) as isize),
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        timeout_ms,
        Some(&raw mut result),
      )
    };

    (answered.0 != 0).then_some((
      (info.ptMinTrackSize.x, info.ptMinTrackSize.y),
      (info.ptMaxTrackSize.x, info.ptMaxTrackSize.y),
    ))
  }

  /// Implements [`crate::NativeWindow::note_sized`].
  pub(crate) fn note_sized(&self, size: (i32, i32)) {
    let is_wpf = self
      .class_name()
      .is_ok_and(|class| size_to_content::is_wpf_class(&class));

    if is_wpf {
      size_to_content::note_sized(self.handle, size);
    }
  }

  /// Implements [`crate::NativeWindow::has_owner_window`].
  pub(crate) fn has_owner_window(&self) -> bool {
    unsafe { GetWindow(self.hwnd(), GW_OWNER) }.0 != 0
  }

  /// Implements [`crate::NativeWindow::owner_window_id`].
  pub(crate) fn owner_window_id(&self) -> Option<WindowId> {
    // SAFETY: A stale handle just returns no owner.
    let owner = unsafe { GetWindow(self.hwnd(), GW_OWNER) };
    (owner.0 != 0).then_some(WindowId(owner.0))
  }

  /// Implements [`crate::NativeWindow::is_cloaked_by_owner`].
  pub(crate) fn is_cloaked_by_owner(&self) -> bool {
    // Checked through the owner rather than `DWM_CLOAKED_INHERITED`: a
    // window with its own shell view is cloaked by the shell along with
    // its owner, which DWM reports as a shell cloak instead.
    let Some(owner) = self.owner_window_id() else {
      return false;
    };

    // SAFETY: No preconditions; a stale handle returns false.
    let is_shown = unsafe { IsWindowVisible(self.hwnd()) }.as_bool();

    is_shown
      && self.is_cloaked().unwrap_or(false)
      && Self::new(owner.0).is_cloaked().unwrap_or(false)
  }

  /// Implements [`crate::NativeWindow::press_keys`].
  pub(crate) fn press_keys(&self, keys: &[Key]) -> crate::Result<bool> {
    let codes = keys
      .iter()
      .map(|key| KeyCode::try_from(*key).map(|code| VIRTUAL_KEY(code.0)))
      .collect::<Result<Vec<_>, _>>()
      .map_err(|_| crate::Error::InvalidKeybinding)?;

    // Checked as late as possible: if another window took the foreground,
    // the keys would land in it instead.
    // SAFETY: No preconditions.
    if unsafe { GetForegroundWindow() } != self.hwnd() {
      return Ok(false);
    }

    let input = |vk: VIRTUAL_KEY, is_release: bool| {
      let mut flags = KEYBD_EVENT_FLAGS(0);
      if is_release {
        flags |= KEYEVENTF_KEYUP;
      }
      if is_extended_key(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
      }

      INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
          ki: KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: SENT_KEY_MARKER,
          },
        },
      }
    };

    // Pressed in order and released in reverse, as a person would.
    let inputs = codes
      .iter()
      .map(|vk| input(*vk, false))
      .chain(codes.iter().rev().map(|vk| input(*vk, true)))
      .collect::<Vec<_>>();

    // SAFETY: `inputs` outlives the call and `cbsize` matches `INPUT`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let sent =
      unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };

    if sent as usize != inputs.len() {
      return Err(windows::core::Error::from_win32().into());
    }

    Ok(true)
  }

  /// Implements [`crate::NativeWindow::process_id`].
  pub(crate) fn process_id(&self) -> u32 {
    let mut process_id = 0u32;
    // SAFETY: `process_id` outlives the call; a stale handle leaves it 0.
    unsafe {
      GetWindowThreadProcessId(self.hwnd(), Some(&raw mut process_id));
    }
    process_id
  }

  /// Implements [`crate::NativeWindow::has_modal_prompt`].
  pub(crate) fn has_modal_prompt(&self) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GW_ENABLEDPOPUP;

    if self.is_enabled() {
      return false;
    }

    // `GW_ENABLEDPOPUP` yields the window itself when it owns no enabled
    // popup. SAFETY: A stale handle just returns a null handle.
    let popup = unsafe { GetWindow(self.hwnd(), GW_ENABLEDPOPUP) };

    popup.0 != 0
      && popup != self.hwnd()
      && unsafe { IsWindowVisible(popup) }.as_bool()
  }

  /// Implements [`crate::NativeWindow::is_hung`].
  pub(crate) fn is_hung(&self) -> bool {
    // SAFETY: A stale handle just returns false.
    unsafe {
      windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow(self.hwnd())
    }
    .as_bool()
  }

  /// Implements [`crate::NativeWindow::is_enabled`].
  pub(crate) fn is_enabled(&self) -> bool {
    // SAFETY: A stale handle just returns false.
    unsafe {
      windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(
        self.hwnd(),
      )
    }
    .as_bool()
  }

  /// Implements [`crate::NativeWindow::enable_async`].
  pub(crate) fn enable_async(&self) {
    super::window_enabler::enable_async(self.handle);
  }

  /// Implements [`crate::NativeWindow::is_top_level`].
  pub(crate) fn is_top_level(&self) -> bool {
    // `GA_PARENT`, unlike `GetParent`, never returns the owner window.
    // SAFETY: A stale handle just makes `GetAncestor` return `HWND(0)`.
    unsafe { GetAncestor(self.hwnd(), GA_PARENT) == GetDesktopWindow() }
  }

  /// Implements [`crate::NativeWindow::has_window_style`].
  pub(crate) fn has_window_style(&self, style: WINDOW_STYLE) -> bool {
    let current_style =
      unsafe { GetWindowLongPtrW(self.hwnd(), GWL_STYLE) };

    #[allow(clippy::cast_possible_wrap)]
    let style = style.0 as isize;
    (current_style & style) != 0
  }

  /// Implements [`crate::NativeWindow::has_window_style_ex`].
  pub(crate) fn has_window_style_ex(
    &self,
    style: WINDOW_EX_STYLE,
  ) -> bool {
    let current_style =
      unsafe { GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE) };

    #[allow(clippy::cast_possible_wrap)]
    let style = style.0 as isize;
    (current_style & style) != 0
  }

  /// The insert-after handle `SetWindowPos` takes for `z_order`, or
  /// `None` for a place behind one of the window's owners or owned
  /// windows, which Windows already keeps in order.
  ///
  /// Windows keeps an owned window above its owners (e.g. an app's
  /// document window over its main window) and moves them together. Asked
  /// to go behind its owner, an owned window lands elsewhere above it;
  /// asked to go behind its owned window, an owner takes that window
  /// along. Either way the owned window jumped over the windows stacked
  /// right above it (the WM's tab bar, its companion), never
  /// counted as placed, and `set_z_order`'s retry moved it again.
  fn insert_after(&self, z_order: &WindowZOrder) -> Option<HWND> {
    match z_order {
      WindowZOrder::TopMost => Some(HWND_TOPMOST),
      WindowZOrder::Top => Some(HWND_TOP),
      WindowZOrder::Normal => Some(HWND_NOTOPMOST),
      WindowZOrder::AfterWindow(window_id) => {
        let target = HWND(window_id.0);

        if window_class::is_owned_by(self.hwnd(), target)
          || window_class::is_owned_by(target, self.hwnd())
        {
          tracing::debug!(
            "Z-order of {:#x} left as Windows keeps it with {:#x}, \
             which it owns or is owned by.",
            self.handle,
            target.0
          );
          return None;
        }

        Some(window_class::insert_after_point(target))
      }
    }
  }

  /// Implements [`crate::NativeWindow::set_window_pos`].
  pub(crate) fn set_window_pos(
    &self,
    z_order: &WindowZOrder,
    rect: &Rect,
    flags: SET_WINDOW_POS_FLAGS,
  ) -> crate::Result<()> {
    let (z_order_hwnd, flags) = match self.insert_after(z_order) {
      Some(z_order_hwnd) => (z_order_hwnd, flags),
      None => (HWND(0), flags | SWP_NOZORDER),
    };

    unsafe {
      SetWindowPos(
        self.hwnd(),
        z_order_hwnd,
        rect.x(),
        rect.y(),
        rect.width(),
        rect.height(),
        flags,
      )
    }?;

    Ok(())
  }

  /// Implements [`crate::NativeWindow::show`].
  pub(crate) fn show(&self) -> crate::Result<()> {
    unsafe { ShowWindowAsync(self.hwnd(), SW_SHOWNA) }.ok()?;
    Ok(())
  }

  /// Implements [`crate::NativeWindow::hide`].
  pub(crate) fn hide(&self) -> crate::Result<()> {
    unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) }.ok()?;
    Ok(())
  }

  /// Implements [`crate::NativeWindow::restore`].
  pub(crate) fn restore(
    &self,
    outer_frame: Option<&Rect>,
  ) -> crate::Result<()> {
    match outer_frame {
      None => {
        unsafe { ShowWindowAsync(self.hwnd(), SW_RESTORE) }.ok()?;
        Ok(())
      }
      Some(rect) => {
        let placement = WINDOWPLACEMENT {
          #[allow(clippy::cast_possible_truncation)]
          length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
          flags: WPF_ASYNCWINDOWPLACEMENT,
          showCmd: SW_RESTORE.0 as u32,
          rcNormalPosition: RECT {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
          },
          ..Default::default()
        };

        unsafe { SetWindowPlacement(self.hwnd(), &raw const placement) }?;
        Ok(())
      }
    }
  }

  /// Implements [`crate::NativeWindow::stop_flashing`].
  pub(crate) fn stop_flashing(&self) {
    #[allow(clippy::cast_possible_truncation)]
    let flash_info = FLASHWINFO {
      cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
      hwnd: self.hwnd(),
      dwFlags: FLASHW_STOP,
      uCount: 0,
      dwTimeout: 0,
    };

    // SAFETY: `flash_info` is a properly initialized `FLASHWINFO` with a
    // valid window handle.
    unsafe { FlashWindowEx(&raw const flash_info) };
  }

  /// Implements [`crate::NativeWindow::set_cloaked`].
  pub(crate) fn set_cloaked(&self, cloaked: bool) -> crate::Result<()> {
    if self.set_view_cloaked(cloaked)? {
      Ok(())
    } else {
      self.report_viewless();
      Err(crate::Error::Platform(
        "Unable to get application view by window handle.".to_string(),
      ))
    }
  }

  /// Implements [`crate::NativeWindow::set_cloaked_or_hidden`].
  pub(crate) fn set_cloaked_or_hidden(
    &self,
    hidden: bool,
  ) -> crate::Result<()> {
    if self.set_view_cloaked(hidden)? {
      // Hidden outright as well while cloaked (e.g. a stack's owned tab,
      // which its owner's uncloak would show), it is shown again too.
      if !hidden && !self.is_visible() {
        return self.show();
      }
      return Ok(());
    }

    self.report_viewless();
    if hidden {
      self.hide()
    } else {
      self.show()
    }
  }

  /// Implements [`crate::NativeWindow::cloak_if_viewed`].
  pub(crate) fn cloak_if_viewed(&self) -> crate::Result<bool> {
    let is_cloaked = self.set_view_cloaked(true)?;
    if !is_cloaked {
      self.report_viewless();
    }
    Ok(is_cloaked)
  }

  /// Logs, once per window, that it has no shell view to cloak it by. Its
  /// fallbacks, hiding it outright or leaving it shown while something
  /// else draws it, can show as flicker.
  fn report_viewless(&self) {
    static REPORTED: LazyLock<Mutex<HashSet<isize>>> =
      LazyLock::new(Mutex::default);

    let is_new = REPORTED
      .lock()
      .is_ok_and(|mut reported| reported.insert(self.hwnd().0));

    if is_new {
      warn!(
        "Window {:#x} ({}, {}) can't be cloaked, as the shell has no view \
         of it (e.g. another window owns it). It is hidden outright or \
         left shown instead, which can flicker.",
        self.hwnd().0,
        self.process_name().unwrap_or_default(),
        self.class_name().unwrap_or_default(),
      );
    }
  }

  /// Cloaks or uncloaks the window through its shell application view.
  ///
  /// Returns `false` if it has none (see [`application_view`]).
  fn set_view_cloaked(&self, cloaked: bool) -> crate::Result<bool> {
    COM_INIT.with(|com_init| -> crate::Result<bool> {
      com_init.borrow_mut().with_retry(|com| {
        let Some(view) = application_view(com, self.hwnd())? else {
          return Ok(false);
        };

        // The shell cloaks and uncloaks an owned window along with its
        // owner, without updating the owned window's own view. One that
        // its owner's uncloak brought back on screen still counts as
        // cloaked there, so cloaking it again would do nothing, leaving
        // e.g. a stack's hidden tab shown. Uncloaking its view first
        // brings the view in line with the window being shown.
        //
        // Only while it is on screen: done to one still cloaked, e.g. a
        // hidden tab cloaked again as its stack is moved, it showed the
        // window between the two calls, a flicker per hidden tab.
        if cloaked
          && self.has_owner_window()
          && self.is_visible()
          && !self.is_cloaked().unwrap_or(false)
        {
          // SAFETY: `view` is a valid view of this window.
          unsafe { view.set_cloak(1, 0) }.ok().map_err(|_| {
            crate::Error::Platform("Failed to uncloak window.".to_string())
          })?;
        }

        // Ref: https://github.com/Ciantic/AltTabAccessor/issues/1#issuecomment-1426877843
        unsafe { view.set_cloak(1, if cloaked { 2 } else { 0 }) }
          .ok()
          .map_err(|_| {
            crate::Error::Platform("Failed to cloak window.".to_string())
          })?;

        Ok(true)
      })
    })
  }

  /// Implements [`crate::NativeWindow::mark_fullscreen`].
  pub(crate) fn mark_fullscreen(
    &self,
    fullscreen: bool,
  ) -> crate::Result<()> {
    COM_INIT.with(|com_init| -> crate::Result<()> {
      com_init.borrow_mut().with_retry(|com| {
        let taskbar_list = com.taskbar_list()?;

        unsafe {
          taskbar_list.MarkFullscreenWindow(self.hwnd(), fullscreen)
        }?;

        Ok(())
      })
    })
  }

  /// Implements [`crate::NativeWindow::set_taskbar_visibility`].
  pub(crate) fn set_taskbar_visibility(
    &self,
    visible: bool,
  ) -> crate::Result<()> {
    COM_INIT.with(|com_init| -> crate::Result<()> {
      com_init.borrow_mut().with_retry(|com| {
        let taskbar_list = com.taskbar_list()?;

        if visible {
          unsafe { taskbar_list.AddTab(self.hwnd())? };
        } else {
          unsafe { taskbar_list.DeleteTab(self.hwnd())? };
        }

        Ok(())
      })
    })
  }

  /// Implements [`crate::NativeWindow::add_window_style_ex`].
  pub(crate) fn add_window_style_ex(&self, style: WINDOW_EX_STYLE) {
    let current_style =
      unsafe { GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE) };

    #[allow(clippy::cast_possible_wrap)]
    if current_style & style.0 as isize == 0 {
      let new_style = current_style | style.0 as isize;

      unsafe { SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, new_style) };
    }
  }

  /// Returns `true` when the window is already at the requested z-order
  /// position, making a `SetWindowPos` call redundant.
  ///
  /// Skipping redundant calls matters for flicker: focus changes reorder
  /// every same-state window in the workspace, and each `SetWindowPos`
  /// (even a positionally no-op one) can invalidate and repaint the target
  /// window. Returns `false` for `HWND_TOP`, whose exact resulting
  /// position cannot be cheaply verified.
  fn is_z_order_correct(handle: isize, z_order_hwnd: HWND) -> bool {
    if z_order_hwnd == HWND_TOPMOST {
      // Raised again, an always-on-top window went over its companion
      // (e.g. a recolored copy), showing it uncolored until restacked, and
      // the retry below always ran and raised it once more.
      window_class::is_on_top(HWND(handle))
    } else if z_order_hwnd == HWND_NOTOPMOST {
      // `HWND_NOTOPMOST` has no effect when the window is already
      // non-topmost.
      // SAFETY: A stale `handle` (window destroyed since it was captured)
      // just makes `GetWindowLongPtrW` return 0, not UB.
      let ex_style =
        unsafe { GetWindowLongPtrW(HWND(handle), GWL_EXSTYLE) };
      #[allow(clippy::cast_possible_wrap)]
      let is_topmost = ex_style & WS_EX_TOPMOST.0 as isize != 0;
      !is_topmost
    } else if z_order_hwnd.0 > 0 {
      // Already positioned directly below the requested insert-after
      // window, past the windows it owns.
      window_class::is_directly_behind(HWND(handle), z_order_hwnd)
    } else {
      false
    }
  }

  /// Implements [`crate::NativeWindow::set_z_order`].
  pub(crate) fn set_z_order(
    &self,
    z_order: &WindowZOrder,
  ) -> crate::Result<()> {
    let Some(z_order_hwnd) = self.insert_after(z_order) else {
      return Ok(());
    };

    // Skip entirely when the window is already in the requested position.
    // This avoids invalidating (and repainting) every window in the
    // workspace on each focus change.
    if Self::is_z_order_correct(self.handle, z_order_hwnd) {
      tracing::debug!("Z-order of {:#x} already as asked.", self.handle);
      return Ok(());
    }

    // `SWP_NOCOPYBITS` is deliberately omitted: the window does not move
    // or resize, so its bits are unchanged — discarding them would
    // force a full repaint of the client area, which flickers on
    // slow-painting apps.
    let flags = SWP_NOACTIVATE
      | SWP_ASYNCWINDOWPOS
      | SWP_SHOWWINDOW
      | SWP_NOMOVE
      | SWP_NOSIZE;

    unsafe { SetWindowPos(self.hwnd(), z_order_hwnd, 0, 0, 0, 0, flags) }?;

    // Z-order can sometimes still be incorrect after the above call --
    // observed with some apps that briefly re-assert their own z-order in
    // response to it. 10ms is a guess at long enough for that to have
    // settled; no completion signal exists to wait on instead. Spawned as
    // a detached `tokio` task rather than awaited here, so this delay
    // never blocks the caller (`redraw_containers`, itself called from
    // `platform_sync`) -- not on the resize/drag/workspace-switch hot
    // path, which never awaits this task or otherwise waits on it.
    let handle = self.handle;
    task::spawn(async move {
      tokio::time::sleep(Duration::from_millis(10)).await;
      // Re-check at fire time: the initial call has usually landed by now,
      // making this retry a no-op that would otherwise repaint the window.
      // Not for a window hidden since, e.g. as a stack's background tab
      // switched away from at once, which `SWP_SHOWWINDOW` would show
      // again.
      // SAFETY: A stale handle just returns false.
      let is_shown = unsafe { IsWindowVisible(HWND(handle)) }.as_bool();
      if is_shown && !Self::is_z_order_correct(handle, z_order_hwnd) {
        tracing::debug!("Z-order of {handle:#x} set again 10 ms later.");
        // SAFETY: A stale `handle` (window destroyed during the 10ms
        // delay) just makes the call fail, which is discarded
        // below.
        let _ = unsafe {
          SetWindowPos(HWND(handle), z_order_hwnd, 0, 0, 0, 0, flags)
        };
      }
    });

    Ok(())
  }

  /// Implements [`crate::NativeWindow::set_title_bar_visibility`].
  pub(crate) fn set_title_bar_visibility(
    &self,
    visible: bool,
  ) -> crate::Result<()> {
    let style = unsafe { GetWindowLongPtrW(self.hwnd(), GWL_STYLE) };

    #[allow(clippy::cast_possible_wrap)]
    let new_style = if visible {
      style | (WS_DLGFRAME.0 as isize)
    } else {
      style & !(WS_DLGFRAME.0 as isize)
    };

    if new_style != style {
      unsafe {
        SetWindowLongPtrW(self.hwnd(), GWL_STYLE, new_style);
        SetWindowPos(
          self.hwnd(),
          HWND_NOTOPMOST,
          0,
          0,
          0,
          0,
          SWP_FRAMECHANGED
            | SWP_NOMOVE
            | SWP_NOSIZE
            | SWP_NOZORDER
            | SWP_NOOWNERZORDER
            | SWP_NOACTIVATE
            | SWP_NOCOPYBITS
            | SWP_NOSENDCHANGING
            | SWP_ASYNCWINDOWPOS,
        )?;
      }
    }

    Ok(())
  }

  /// Implements [`crate::NativeWindow::set_native_border_hidden`].
  ///
  /// Windows 11 draws a 1px border on the window's outer edge, inside the
  /// area a self-drawn border overlay rings. With both present the two are
  /// visible as separate lines, so the OS one is suppressed wherever
  /// `GlazeWM` draws its own.
  ///
  /// Suppressed via `DWMWA_COLOR_NONE` rather than by matching the
  /// overlay's color: the overlay's radius, width and color are all
  /// independently configurable, so no OS border value makes the two
  /// agree.
  ///
  /// `DWMWA_BORDER_COLOR` is Windows 11 (build 22000) and later. On
  /// earlier builds `DwmSetWindowAttribute` fails and the `Err` is
  /// returned for the caller to ignore -- there is no OS border there.
  pub(crate) fn set_native_border_hidden(
    &self,
    hidden: bool,
  ) -> crate::Result<()> {
    let color = if hidden {
      DWMWA_COLOR_NONE
    } else {
      DWMWA_COLOR_DEFAULT
    };

    // SAFETY: `hwnd` is a valid window handle, and `color` is a
    // stack-allocated `u32` live for the duration of the call -- the size
    // `DWMWA_BORDER_COLOR` expects.
    unsafe {
      #[allow(clippy::cast_possible_truncation)]
      DwmSetWindowAttribute(
        self.hwnd(),
        DWMWA_BORDER_COLOR,
        std::ptr::from_ref(&color).cast(),
        std::mem::size_of::<u32>() as u32,
      )?;
    }

    Ok(())
  }

  /// Implements [`crate::NativeWindow::set_corner_style`].
  pub(crate) fn set_corner_style(
    &self,
    corner_style: &CornerStyle,
  ) -> crate::Result<()> {
    let corner_preference = match corner_style {
      CornerStyle::Default => DWMWCP_DEFAULT,
      CornerStyle::Square => DWMWCP_DONOTROUND,
      CornerStyle::Rounded => DWMWCP_ROUND,
      CornerStyle::SmallRounded => DWMWCP_ROUNDSMALL,
    };

    unsafe {
      #[allow(clippy::cast_possible_truncation)]
      DwmSetWindowAttribute(
        self.hwnd(),
        DWMWA_WINDOW_CORNER_PREFERENCE,
        std::ptr::from_ref(&(corner_preference.0)).cast(),
        std::mem::size_of::<i32>() as u32,
      )?;
    }

    Ok(())
  }

  /// Implements [`crate::NativeWindow::set_transparency`].
  pub(crate) fn set_transparency(
    &self,
    opacity_value: &OpacityValue,
  ) -> crate::Result<()> {
    // Make the window layered if it isn't already.
    self.add_window_style_ex(WS_EX_LAYERED);

    unsafe {
      SetLayeredWindowAttributes(
        self.hwnd(),
        None,
        opacity_value.to_alpha(),
        LWA_ALPHA,
      )?;
    }

    Ok(())
  }

  /// Implements [`crate::NativeWindow::adjust_transparency`].
  pub(crate) fn adjust_transparency(
    &self,
    opacity_delta: &Delta<OpacityValue>,
  ) -> crate::Result<()> {
    let mut alpha = u8::MAX;
    let mut flag = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();

    // Any other window is opaque, and has no attributes to get.
    if self.has_window_style_ex(WS_EX_LAYERED) {
      unsafe {
        GetLayeredWindowAttributes(
          self.hwnd(),
          None,
          Some(&raw mut alpha),
          Some(&raw mut flag),
        )?;
      }
    }

    if flag.contains(LWA_COLORKEY) {
      return Err(crate::Error::Platform(
        "Window uses color key for its transparency and cannot be adjusted."
          .to_string(),
      ));
    }

    let target_alpha = if opacity_delta.is_negative {
      alpha.saturating_sub(opacity_delta.inner.to_alpha())
    } else {
      alpha.saturating_add(opacity_delta.inner.to_alpha())
    };

    self.set_transparency(&OpacityValue::from_alpha(target_alpha))
  }

  /// Implements [`crate::NativeWindow::layered_alpha`].
  pub(crate) fn layered_alpha(&self) -> crate::Result<Option<u8>> {
    if !self.has_window_style_ex(WS_EX_LAYERED) {
      return Ok(None);
    }

    let mut alpha = u8::MAX;
    let mut flag = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();

    // SAFETY: `self.hwnd()` is a valid window handle. `alpha` and `flag`
    // are stack-allocated out-parameters live for the duration of the
    // call.
    unsafe {
      GetLayeredWindowAttributes(
        self.hwnd(),
        None,
        Some(&raw mut alpha),
        Some(&raw mut flag),
      )?;
    }

    Ok(flag.contains(LWA_ALPHA).then_some(alpha))
  }

  /// Implements [`crate::NativeWindow::reassert_transparency`].
  pub(crate) fn reassert_transparency(&self) -> crate::Result<()> {
    let Some(alpha) = self.layered_alpha()? else {
      return Ok(());
    };

    // SAFETY: `self.hwnd()` is a valid window handle.
    unsafe {
      SetLayeredWindowAttributes(self.hwnd(), None, alpha, LWA_ALPHA)?;
    }

    Ok(())
  }

  /// Whether the window is cloaked. For some UWP apps, `WS_VISIBLE` will
  /// be present even if the window isn't actually visible. The
  /// `DWMWA_CLOAKED` attribute is used to check whether these apps are
  /// visible.
  pub(crate) fn is_cloaked(&self) -> crate::Result<bool> {
    let mut cloaked = 0u32;

    unsafe {
      #[allow(clippy::cast_possible_truncation)]
      DwmGetWindowAttribute(
        self.hwnd(),
        DWMWA_CLOAKED,
        std::ptr::from_mut::<u32>(&mut cloaked).cast(),
        std::mem::size_of::<u32>() as u32,
      )
    }?;

    Ok(cloaked != 0)
  }
}

impl PartialEq for NativeWindow {
  fn eq(&self, other: &Self) -> bool {
    self.handle == other.handle
  }
}

impl Eq for NativeWindow {}

impl From<NativeWindow> for crate::NativeWindow {
  fn from(window: NativeWindow) -> Self {
    crate::NativeWindow { inner: window }
  }
}

/// Implements [`Dispatcher::visible_windows`].
pub(crate) fn visible_windows(
  _: &Dispatcher,
) -> crate::Result<Vec<crate::NativeWindow>> {
  let mut handles: Vec<isize> = Vec::new();

  #[allow(clippy::items_after_statements)]
  extern "system" fn visible_windows_proc(
    handle: HWND,
    data: LPARAM,
  ) -> BOOL {
    let handles = data.0 as *mut Vec<isize>;
    unsafe { (*handles).push(handle.0) };
    true.into()
  }

  unsafe {
    EnumWindows(
      Some(visible_windows_proc),
      LPARAM(std::ptr::from_mut(&mut handles) as _),
    )
  }?;

  Ok(
    handles
      .into_iter()
      .map(NativeWindow::new)
      .filter(NativeWindow::is_visible)
      .map(Into::into)
      .collect(),
  )
}

/// Implements [`Dispatcher::focused_window`].
pub(crate) fn focused_window(_: &Dispatcher) -> crate::NativeWindow {
  let handle = unsafe { GetForegroundWindow() };
  NativeWindow::new(handle.0).into()
}

/// The `MINMAXINFO` defaults the system hands a top-level window with
/// `WM_GETMINMAXINFO` (see its documentation): tracking sizes from
/// `SM_C?MINTRACK` and `SM_C?MAXTRACK`, maximized size from
/// `SM_C?MAXIMIZED`, at the primary monitor's top-left less the frame.
fn default_min_max_info() -> MINMAXINFO {
  // SAFETY: No preconditions.
  let metric = |index| unsafe { GetSystemMetrics(index) };
  let max_size = POINT {
    x: metric(SM_CXMAXIMIZED),
    y: metric(SM_CYMAXIMIZED),
  };
  let frame = (max_size.x - metric(SM_CXSCREEN)) / 2;

  MINMAXINFO {
    ptReserved: POINT::default(),
    ptMaxSize: max_size,
    ptMaxPosition: POINT {
      x: -frame,
      y: -frame,
    },
    ptMinTrackSize: POINT {
      x: metric(SM_CXMINTRACK),
      y: metric(SM_CYMINTRACK),
    },
    ptMaxTrackSize: POINT {
      x: metric(SM_CXMAXTRACK),
      y: metric(SM_CYMAXTRACK),
    },
  }
}

/// A yes-or-no `class` of `process`'s token (e.g. `TokenElevation`), or
/// `None` if it can't be queried.
fn token_flag(
  process: HANDLE,
  class: TOKEN_INFORMATION_CLASS,
) -> Option<bool> {
  let mut token = HANDLE::default();
  // SAFETY: `token` outlives the call.
  unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }
    .ok()?;

  // `TOKEN_ELEVATION` and `TokenUIAccess` are both a `u32`.
  let mut value = 0u32;
  let mut length = 0u32;
  // SAFETY: `value` outlives the call, and its size is passed along.
  #[allow(clippy::cast_possible_truncation)]
  let result = unsafe {
    GetTokenInformation(
      token,
      class,
      Some((&raw mut value).cast()),
      std::mem::size_of::<u32>() as u32,
      &raw mut length,
    )
  };

  // SAFETY: `token` was opened above.
  let _ = unsafe { CloseHandle(token) };

  result.ok().map(|()| value != 0)
}

/// Whether `vk` is sent with `KEYEVENTF_EXTENDEDKEY`, without which e.g.
/// the arrow keys arrive as their numpad counterparts.
fn is_extended_key(vk: VIRTUAL_KEY) -> bool {
  [
    VK_LEFT,
    VK_RIGHT,
    VK_UP,
    VK_DOWN,
    VK_HOME,
    VK_END,
    VK_PRIOR,
    VK_NEXT,
    VK_INSERT,
    VK_DELETE,
    VK_DIVIDE,
    VK_NUMLOCK,
    VK_RCONTROL,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
    VK_APPS,
  ]
  .contains(&vk)
}

/// Implements [`Dispatcher::is_foreground_interacting`].
pub(crate) fn is_foreground_interacting() -> bool {
  let mut info = GUITHREADINFO {
    #[allow(clippy::cast_possible_truncation)]
    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
    ..Default::default()
  };

  // SAFETY: `info` is a `GUITHREADINFO` with `cbSize` set, as required;
  // thread `0` is the foreground thread.
  if unsafe { GetGUIThreadInfo(0, &raw mut info) }.is_err() {
    return false;
  }

  let busy_flags = GUI_INMENUMODE
    | GUI_POPUPMENUMODE
    | GUI_SYSTEMMENUMODE
    | GUI_INMOVESIZE;

  (info.flags & busy_flags).0 != 0
    || info.hwndCapture.0 != 0
    || info.hwndMenuOwner.0 != 0
}

/// Implements [`Dispatcher::window_from_point`].
pub(crate) fn window_from_point(
  point: &Point,
  _: &Dispatcher,
) -> Option<crate::NativeWindow> {
  let point = POINT {
    x: point.x,
    y: point.y,
  };

  let handle = unsafe { WindowFromPoint(point) };
  if handle.0 == 0 {
    return None;
  }

  let root = unsafe { GetAncestor(handle, GA_ROOT) };
  if root.0 == 0 {
    return None;
  }

  Some(NativeWindow::new(root.0).into())
}

/// Implements [`Dispatcher::reset_focus`].
pub(crate) fn reset_focus(_dispatcher: &Dispatcher) -> crate::Result<()> {
  desktop_window().focus()
}

/// Lets this process set the foreground window, by sending an input to
/// it first.
///
/// Must not be called on the event loop thread: `SendInput` waits on the
/// low-level hooks, which run there.
pub(crate) fn send_foreground_input() {
  let input = [INPUT {
    r#type: INPUT_MOUSE,
    Anonymous: INPUT_0 {
      mi: MOUSEINPUT {
        dwExtraInfo: FOREGROUND_INPUT_IDENTIFIER as usize,
        ..Default::default()
      },
    },
  }];

  // SAFETY: `input` is a valid, fully initialized array that outlives the
  // call.
  #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
  unsafe {
    SendInput(&input, std::mem::size_of::<INPUT>() as i32)
  };
}

/// Gets the `NativeWindow` instance of the desktop window.
///
/// This is the explorer.exe wallpaper window (i.e. "Progman"). If
/// explorer.exe isn't running, then default to the desktop window below
/// the wallpaper window.
#[must_use]
fn desktop_window() -> NativeWindow {
  let handle = match unsafe { GetShellWindow() } {
    HWND(0) => unsafe { GetDesktopWindow() },
    handle => handle,
  };

  NativeWindow::new(handle.0)
}

/// `hwnd`'s shell application view, or `None` if it has none: the shell
/// keeps views of app windows only, not e.g. of the windows an app's main
/// window owns.
fn application_view(
  com: &ComInit,
  hwnd: HWND,
) -> crate::Result<Option<IApplicationView>> {
  let view_collection = com.application_view_collection()?;

  let mut view: Option<IApplicationView> = None;
  // SAFETY: `view` outlives the call, which only writes to it.
  let found =
    unsafe { view_collection.get_view_for_hwnd(hwnd.0, &raw mut view) };

  // A window without a view, rather than stale interfaces, so not worth
  // the retry's refresh.
  if found == TYPE_E_ELEMENTNOTFOUND {
    return Ok(None);
  }
  found.ok()?;

  Ok(view)
}

/// Reads the OS's current accent/colorization color via
/// `DwmGetColorizationColor`, for `BorderColorSource`'s `"accent"` value.
///
/// Not tied to a specific window -- this is a system-wide color, the same
/// one Windows uses to tint title bars/taskbar when the user has that
/// personalization option enabled. The public `system_accent_color`
/// wrapper (`system_accent_color.rs`) caches this with a short TTL rather
/// than calling straight through on every border resolution; this inner
/// function itself performs no caching of its own.
pub(crate) fn system_accent_color() -> crate::Result<Color> {
  let mut argb: u32 = 0;
  let mut opaque_blend = BOOL(0);

  // SAFETY: `argb` and `opaque_blend` are stack-allocated out-params, live
  // for the duration of this call.
  unsafe {
    DwmGetColorizationColor(&raw mut argb, &raw mut opaque_blend)
  }?;

  #[allow(clippy::cast_possible_truncation)]
  Ok(Color {
    r: ((argb >> 16) & 0xFF) as u8,
    g: ((argb >> 8) & 0xFF) as u8,
    b: (argb & 0xFF) as u8,
    a: 255,
  })
}
