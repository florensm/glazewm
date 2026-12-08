//! Icons of managed windows, fetched off the UI thread and drawn into the
//! WM's own pictures.
//!
//! Apps such as WPF set their icon with `WM_SETICON`, so the class icon is
//! often empty and the real one has to be asked for with `WM_GETICON`.
//! That is a cross-process message, which would freeze the thread drawing
//! the WM's own windows (its event loop) while a busy app takes its time
//! to answer.
//! It is therefore sent from a worker thread with `SMTO_ABORTIFHUNG` and a
//! short timeout, and the result cached per window.
//!
//! The cache is shared by the overview's and the tab bars' threads, so a
//! copy it lets go of is only destroyed once no thread still draws it.

use std::{
  collections::HashMap,
  sync::{
    mpsc::{self, Sender},
    Arc, Mutex, OnceLock, PoisonError,
  },
  thread,
};

use windows::Win32::{
  Foundation::{HWND, LPARAM, WPARAM},
  UI::WindowsAndMessaging::{
    CopyIcon, DestroyIcon, DrawIconEx, GetClassLongPtrW, IsWindow,
    PostMessageW, SendMessageTimeoutW, DI_NORMAL, GCLP_HICON,
    GCLP_HICONSM, HICON, ICON_BIG, ICON_SMALL, ICON_SMALL2,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_GETICON,
  },
};

use crate::{paint, surface::Surface, Rect};

/// How long an app gets to answer `WM_GETICON`.
const ICON_TIMEOUT_MS: u32 = 100;

/// A copy of a window's icon, destroyed with the last of its holders.
struct OwnedIcon(isize);

impl OwnedIcon {
  fn handle(&self) -> HICON {
    HICON(self.0)
  }
}

impl Drop for OwnedIcon {
  fn drop(&mut self) {
    // SAFETY: A copy `fetch_icon` made for this value alone, destroyed
    // only here.
    unsafe {
      let _ = DestroyIcon(self.handle());
    }
  }
}

enum CachedIcon {
  /// A fetch is queued or running.
  Pending,
  /// The window's icon, or `None` if it has none.
  Ready(Option<Arc<OwnedIcon>>),
}

/// An icon to draw.
enum Icon {
  /// The cache's copy, kept alive while it is drawn.
  Cached(Arc<OwnedIcon>),
  /// The window class's own, which lives as long as the class.
  Class(HICON),
}

impl Icon {
  fn handle(&self) -> HICON {
    match self {
      Self::Cached(icon) => icon.handle(),
      Self::Class(icon) => *icon,
    }
  }
}

/// A request to fetch `window`'s icon, then post `notify_msg` to `notify`.
struct Request {
  window: isize,
  notify: isize,
  notify_msg: u32,
}

fn cache() -> &'static Mutex<HashMap<isize, CachedIcon>> {
  static CACHE: OnceLock<Mutex<HashMap<isize, CachedIcon>>> =
    OnceLock::new();
  CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn worker() -> Option<&'static Mutex<Sender<Request>>> {
  static WORKER: OnceLock<Option<Mutex<Sender<Request>>>> =
    OnceLock::new();

  WORKER
    .get_or_init(|| {
      let (sender, receiver) = mpsc::channel::<Request>();

      let spawned = thread::Builder::new()
        .name("window-icons".to_string())
        .spawn(move || {
          for request in receiver {
            let icon = fetch_icon(HWND(request.window))
              .map(|icon| Arc::new(OwnedIcon(icon)));

            // Replaces any copy fetched for it before, e.g. by a fetch
            // queued again after `invalidate` dropped a pending one.
            cache()
              .lock()
              .unwrap_or_else(PoisonError::into_inner)
              .insert(request.window, CachedIcon::Ready(icon));

            // SAFETY: Posting to a destroyed window just fails.
            unsafe {
              let _ = PostMessageW(
                HWND(request.notify),
                request.notify_msg,
                WPARAM(request.window.cast_unsigned()),
                LPARAM(0),
              );
            }
          }
        });

      match spawned {
        Ok(_) => Some(Mutex::new(sender)),
        Err(err) => {
          tracing::warn!("Failed to start window icon thread: {err}");
          None
        }
      }
    })
    .as_ref()
}

/// Returns `window`'s icon once fetched, its class icon meanwhile, or
/// `None` if it has none.
///
/// The first call for a window queues a fetch and returns its class icon
/// meanwhile; `notify_msg` is posted to `notify` once the real icon is
/// cached.
fn icon_for(window: isize, notify: HWND, notify_msg: u32) -> Option<Icon> {
  let class = || class_icon(HWND(window)).map(Icon::Class);
  let mut cache = cache().lock().unwrap_or_else(PoisonError::into_inner);

  match cache.get(&window) {
    Some(CachedIcon::Ready(icon)) => {
      return icon.as_ref().map(|icon| Icon::Cached(Arc::clone(icon)));
    }
    Some(CachedIcon::Pending) => return class(),
    None => {}
  }

  let Some(worker) = worker() else {
    return class();
  };

  let request = Request {
    window,
    notify: notify.0,
    notify_msg,
  };

  if worker
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    .send(request)
    .is_ok()
  {
    cache.insert(window, CachedIcon::Pending);
  }

  class()
}

/// Blends the icon of window `hwnd` into `rect` of `surface`. `notify` is
/// as for `icon_for`.
pub(crate) fn draw_window_icon(
  surface: &mut Surface,
  hwnd: isize,
  rect: &Rect,
  opacity: f32,
  (notify, notify_msg): (HWND, u32),
) {
  let size = rect.width().min(rect.height());
  let Some(icon) = icon_for(hwnd, notify, notify_msg) else {
    return;
  };
  let Some(pixels) = draw_icon(icon.handle(), size) else {
    return;
  };

  surface
    .canvas()
    .draw_premultiplied(rect.left, rect.top, &pixels, size, opacity);
}

/// Premultiplied pixels of `icon` drawn at `size` x `size`.
///
/// Icons carry their transparency in a mask GDI won't hand over, so the
/// icon is drawn onto black and onto white and the difference recovered.
fn draw_icon(icon: HICON, size: i32) -> Option<Vec<u32>> {
  let draw_on = |background: u32| -> Option<Vec<u32>> {
    let mut scratch = Surface::new(size, size)?;
    scratch.pixels().fill(background);

    // SAFETY: `scratch` owns a valid DC, and `icon` is held by the caller
    // for the call: the cache's copy or its class's own.
    unsafe {
      DrawIconEx(scratch.dc, 0, 0, icon, size, size, 0, None, DI_NORMAL)
        .ok()?;
    }

    Some(scratch.pixels().to_vec())
  };

  let on_black = draw_on(0)?;
  let on_white = draw_on(0x00ff_ffff)?;
  Some(paint::matte_from_backgrounds(&on_black, &on_white))
}

/// Drops the cached icon of `window`, so it is fetched again next time
/// (e.g. after its title changed, which apps often do with their icon).
pub(crate) fn invalidate(window: isize) {
  cache()
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    .remove(&window);
}

/// Drops the cached icons of windows that have since been destroyed.
pub(crate) fn forget_closed() {
  cache()
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    // SAFETY: Any handle value may be checked; a stale one returns false.
    .retain(|window, _| unsafe { IsWindow(HWND(*window)) }.as_bool());
}

/// Asks `window` for its icon, falling back to its class icon. Returns an
/// owned copy.
fn fetch_icon(window: HWND) -> Option<isize> {
  let asked =
    [ICON_SMALL2, ICON_SMALL, ICON_BIG]
      .into_iter()
      .find_map(|kind| {
        let mut result = 0usize;

        // SAFETY: `result` outlives the call. A hung or slow app makes the
        // call fail after `ICON_TIMEOUT_MS` instead of blocking.
        let answered = unsafe {
          SendMessageTimeoutW(
            window,
            WM_GETICON,
            WPARAM(kind as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            ICON_TIMEOUT_MS,
            Some(&raw mut result),
          )
        };

        let icon = isize::try_from(result).unwrap_or_default();
        (answered.0 != 0 && icon != 0).then_some(HICON(icon))
      });

  let icon = asked.or_else(|| class_icon(window))?;

  // A copy, since the app may destroy its icon at any time.
  // SAFETY: `icon` is a valid icon handle or makes `CopyIcon` fail.
  unsafe { CopyIcon(icon) }.ok().map(|copy| copy.0)
}

/// The window class's small (or large) icon. Read without messaging the
/// window, so it never blocks.
fn class_icon(window: HWND) -> Option<HICON> {
  [GCLP_HICONSM, GCLP_HICON].into_iter().find_map(|index| {
    // SAFETY: A stale handle just returns 0.
    let handle = unsafe { GetClassLongPtrW(window, index) };
    isize::try_from(handle)
      .ok()
      .filter(|handle| *handle != 0)
      .map(HICON)
  })
}
