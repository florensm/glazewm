use std::{
  collections::HashSet,
  sync::{LazyLock, Mutex, OnceLock},
};

use windows::{
  core::{w, PCWSTR},
  Win32::{
    Foundation::{BOOL, E_ACCESSDENIED, HWND},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
    UI::WindowsAndMessaging::{
      DestroyWindow, GetClassNameW, GetWindow, SetLayeredWindowAttributes,
      SetWindowPos, ShowWindow, GW_HWNDPREV, HWND_BOTTOM, HWND_TOPMOST,
      LWA_ALPHA, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
      SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
      SW_HIDE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
      WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    },
  },
};

use crate::{
  window_class::{self, DeferredPositions},
  Rect, StyleBlend, SurrogateBatch,
};

/// Which overlay an [`OverlayWindow`] backs; each gets its own window
/// class so the overlays can be told apart in z-order dumps.
#[derive(Clone, Copy, Debug)]
pub(crate) enum OverlayKind {
  Backdrop,
  Border,
  DropIndicator,
  /// The blur behind a drop indicator.
  DropIndicatorGlass,
  BackdropSource,
}

impl OverlayKind {
  fn class_name(self) -> PCWSTR {
    match self {
      Self::Backdrop => w!("GlazeWM_BackdropOverlay"),
      Self::Border => w!("GlazeWM_BorderOverlay"),
      Self::DropIndicator => w!("GlazeWM_DropIndicator"),
      Self::DropIndicatorGlass => w!("GlazeWM_DropIndicatorGlass"),
      Self::BackdropSource => w!("GlazeWM_BackdropSource"),
    }
  }

  /// Whether `hwnd` is a backdrop or border overlay window.
  ///
  /// Leaves out the drop indicator, which is in front of every window
  /// rather than behind one of its own, and its glass, which covers the
  /// windows below it.
  pub(crate) fn is_overlay(hwnd: HWND) -> bool {
    let mut buf = [0u16; 32];
    // SAFETY: `buf` outlives the call; a stale `hwnd` just returns 0.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let name = &buf[..usize::try_from(len).unwrap_or(0)];

    [Self::Backdrop, Self::Border].iter().any(|kind| {
      let class_name = kind.class_name();
      // SAFETY: `class_name` returns a static, null-terminated literal.
      unsafe { class_name.as_wide() == name }
    })
  }

  /// Whether its window is layered. That lets a border or backdrop source
  /// be hidden by its alpha while thumbnails of it still draw it (see
  /// [`OverlayWindow::set_alpha`]), and keeps the drop indicator, which
  /// covers a whole monitor in front of everything, out of
  /// `WindowFromPoint`.
  ///
  /// The drop indicator's glass isn't, as a host backdrop brush isn't
  /// documented to work there. So it can take clicks, and mustn't outlast
  /// the drag: until then, the dragged window is over it at the cursor.
  fn is_layered(self) -> bool {
    matches!(
      self,
      Self::Border | Self::BackdropSource | Self::DropIndicator
    )
  }

  fn registered(self) -> &'static OnceLock<()> {
    static BACKDROP: OnceLock<()> = OnceLock::new();
    static BORDER: OnceLock<()> = OnceLock::new();
    static DROP_INDICATOR: OnceLock<()> = OnceLock::new();
    static DROP_INDICATOR_GLASS: OnceLock<()> = OnceLock::new();
    static BACKDROP_SOURCE: OnceLock<()> = OnceLock::new();

    match self {
      Self::Backdrop => &BACKDROP,
      Self::Border => &BORDER,
      Self::DropIndicator => &DROP_INDICATOR,
      Self::DropIndicatorGlass => &DROP_INDICATOR_GLASS,
      Self::BackdropSource => &BACKDROP_SOURCE,
    }
  }

  /// Prefix for log and error messages.
  fn label(self) -> &'static str {
    match self {
      Self::Backdrop => "Backdrop overlay",
      Self::Border => "Border overlay",
      Self::DropIndicator => "Drop indicator",
      Self::DropIndicatorGlass => "Drop indicator glass",
      Self::BackdropSource => "Backdrop source",
    }
  }
}

/// Side of its anchor an [`OverlayWindow`] is kept on in z-order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stacking {
  Behind,
  InFront,
}

impl Stacking {
  /// Preposition for log messages.
  fn label(self) -> &'static str {
    match self {
      Self::Behind => "behind",
      Self::InFront => "in front of",
    }
  }
}

/// The Win32 window behind an overlay (backdrop, border or drop
/// indicator): a click-through popup, rendered entirely by a composition
/// visual tree, kept directly behind an anchor window in z-order, or in
/// front of every window.
///
/// Destroys the window on drop. An overlay must drop its visual tree
/// first, since that is rooted to this `HWND`.
///
/// A border can be kept in front of its anchor instead (see
/// [`set_stacking`](Self::set_stacking)).
pub(crate) struct OverlayWindow {
  /// Raw handle, so the overlay is `Send` even though `HWND` is not.
  hwnd: isize,

  kind: OverlayKind,

  /// What this overlay was last placed behind: a window, or one of the
  /// `HWND_*` places in the z-order. Tracked so callers can skip a
  /// `SetWindowPos` when neither it nor the rect changed.
  anchor: isize,

  /// Which side of `anchor` it is kept on.
  stacking: Stacking,

  /// Whether the window is shown. Tracked rather than inferred from a
  /// rect change, so re-showing at an unchanged rect still goes through
  /// [`place`](Self::place) and reapplies `SWP_SHOWWINDOW`.
  is_visible: bool,
}

impl OverlayWindow {
  /// Creates the window at `rect`, hidden, to be shown behind `anchor` by
  /// [`place`](Self::place) once its visual tree exists.
  pub(crate) fn create(
    kind: OverlayKind,
    rect: &Rect,
    anchor: HWND,
  ) -> crate::Result<Self> {
    window_class::ensure_class_registered(
      kind.registered(),
      kind.class_name(),
      window_class::default_wnd_proc,
    );

    // `WS_EX_TRANSPARENT` is mandatory, not cosmetic: overlays live on the
    // WM's thread, which never pumps a Win32 message queue, so Windows
    // treats them as hung. A hit-testable overlay shows the busy cursor
    // and swallows clicks. `WS_EX_NOREDIRECTIONBITMAP` skips the GDI
    // surface the composition visual tree replaces.
    let mut ex_style = WS_EX_NOACTIVATE
      | WS_EX_TOOLWINDOW
      | WS_EX_TRANSPARENT
      | WS_EX_NOREDIRECTIONBITMAP;
    if kind.is_layered() {
      ex_style |= WS_EX_LAYERED;
    }

    let hwnd = window_class::create_popup(
      kind.class_name(),
      ex_style,
      rect,
      &kind.label().to_lowercase(),
    )?;

    let window = Self {
      hwnd: hwnd.0,
      kind,
      anchor: anchor.0,
      stacking: Stacking::Behind,
      is_visible: false,
    };

    // A layered window shows nothing until its alpha is first set.
    if kind.is_layered() {
      window.set_alpha(u8::MAX)?;
    }

    Ok(window)
  }

  pub(crate) fn hwnd(&self) -> HWND {
    HWND(self.hwnd)
  }

  pub(crate) fn anchor(&self) -> HWND {
    HWND(self.anchor)
  }

  pub(crate) fn is_visible(&self) -> bool {
    self.is_visible
  }

  /// Keeps the window on the `stacking` side of its anchor from its next
  /// [`place`](Self::place) on, which a change forces through.
  pub(crate) fn set_stacking(&mut self, stacking: Stacking) {
    if self.stacking != stacking {
      self.stacking = stacking;
      self.mark_stale();
    }
  }

  /// Whether a [`place`](Self::place) at `anchor` would change nothing
  /// beyond geometry the caller already knows is unchanged.
  pub(crate) fn is_placed_at(&self, anchor: HWND) -> bool {
    self.is_visible && self.anchor == anchor.0
  }

  /// Makes the next caller-side no-op check fail, so the following
  /// [`place`](Self::place) goes through even at an unchanged rect and
  /// anchor. Does not hide the window.
  pub(crate) fn mark_stale(&mut self) {
    self.is_visible = false;
  }

  /// Insert-after handle that puts the window on its side of `anchor`, or
  /// `None` if it is known to be there.
  fn insert_after(&self, anchor: HWND) -> Option<HWND> {
    match self.stacking {
      Stacking::Behind => Some(window_class::insert_after_point(anchor)),
      Stacking::InFront => {
        window_class::match_z_band(self.hwnd(), anchor);
        window_class::insert_in_front_point(self.hwnd(), anchor)
      }
    }
  }

  /// Moves the window to `rect` on its side of `anchor` and shows it,
  /// returning whether it did. Logs a failure itself.
  ///
  /// Leaves the tracked state untouched on failure, so the next call
  /// retries.
  pub(crate) fn place(&mut self, rect: &Rect, anchor: HWND) -> bool {
    let _scope = crate::perf::scope(crate::perf::Stage::OverlayPlace);

    let insert_after = self.insert_after(anchor);
    let mut flags = SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_SHOWWINDOW;
    if insert_after.is_none() {
      flags |= SWP_NOZORDER;
    }

    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
    let placed = unsafe {
      SetWindowPos(
        self.hwnd(),
        insert_after.unwrap_or_default(),
        rect.x(),
        rect.y(),
        rect.width(),
        rect.height(),
        flags,
      )
    };

    if let Err(err) = placed {
      self.report_place_failure(anchor, &err);
      return false;
    }

    if !self.is_visible {
      tracing::debug!(
        "{} {:#x} shown {} {:#x}.",
        self.kind.label(),
        self.hwnd,
        self.stacking.label(),
        anchor.0
      );
    }
    self.anchor = anchor.0;
    self.is_visible = true;
    true
  }

  /// Shows the window at `rect` at the bottom of the z-order, for a window
  /// only thumbnails of it show (see [`set_alpha`](Self::set_alpha)):
  /// there nothing settles behind or in front of it, and where it is
  /// doesn't change what they show.
  pub(crate) fn place_at_bottom(
    &mut self,
    rect: &Rect,
  ) -> crate::Result<()> {
    self.place_at(rect, HWND_BOTTOM)
  }

  /// Shows the window at `rect` in front of every other window, the
  /// always-on-top ones included.
  ///
  /// Those raised later still go in front of it.
  pub(crate) fn place_on_top(&mut self, rect: &Rect) -> crate::Result<()> {
    self.place_at(rect, HWND_TOPMOST)
  }

  /// Shows the window at `rect`, at `insert_after` in the z-order.
  fn place_at(
    &mut self,
    rect: &Rect,
    insert_after: HWND,
  ) -> crate::Result<()> {
    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
    unsafe {
      SetWindowPos(
        self.hwnd(),
        insert_after,
        rect.x(),
        rect.y(),
        rect.width(),
        rect.height(),
        SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_SHOWWINDOW,
      )
    }
    .map_err(|err| {
      crate::Error::Platform(format!(
        "{} placement failed: {err}.",
        self.kind.label()
      ))
    })?;

    self.anchor = insert_after.0;
    self.is_visible = true;
    Ok(())
  }

  /// Logs a failed [`place`](Self::place).
  ///
  /// Being denied access repeats on every retry, so it is logged once per
  /// anchor: Windows refuses to order a window behind one of an app with
  /// a higher integrity level (e.g. run as administrator), and every
  /// window while the secure desktop (UAC prompt, lock screen) is up.
  fn report_place_failure(
    &self,
    anchor: HWND,
    err: &windows::core::Error,
  ) {
    static DENIED_ANCHORS: LazyLock<Mutex<HashSet<isize>>> =
      LazyLock::new(Mutex::default);

    if err.code() != E_ACCESSDENIED {
      tracing::warn!("{} SetWindowPos failed: {err}.", self.kind.label());
      return;
    }

    let is_new = DENIED_ANCHORS
      .lock()
      .is_ok_and(|mut anchors| anchors.insert(anchor.0));

    if is_new {
      tracing::warn!(
        "{} can't be placed {} window {:#x}: access denied, as for a \
         window of an app run as administrator when GlazeWM isn't. \
         Further denials for that window aren't logged.",
        self.kind.label(),
        self.stacking.label(),
        anchor.0
      );
    }
  }

  /// Puts the window back on its side of `anchor` if it has drifted,
  /// without touching its rect.
  ///
  /// `force` skips the drift check of one behind. Callers pass it when
  /// `anchor`'s own z-order changed earlier in the same tick:
  /// `NativeWindow::set_z_order` uses `SWP_ASYNCWINDOWPOS`, so
  /// `GW_HWNDPREV` can still report the old, correct-looking order, and
  /// skipping would strand the overlay in front of its window once the
  /// move lands. One in front has to follow once it landed either way.
  pub(crate) fn sync_z_order(
    &mut self,
    anchor: HWND,
    force: bool,
  ) -> crate::Result<()> {
    // The overlay has to be in the anchor's band first, or the OS refuses
    // to leave it directly behind a topmost window.
    window_class::match_z_band(self.hwnd(), anchor);

    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
    let prev = unsafe { GetWindow(self.hwnd(), GW_HWNDPREV) };

    let insert_after = match self.stacking {
      Stacking::Behind => {
        let insert_after = window_class::insert_after_point(anchor);

        // The window's other overlay may sit in between: backdrop and
        // border don't overlap, so their relative order is invisible, and
        // insisting on one made each re-stack displace the other every
        // tick.
        let is_settled = prev == insert_after
          || (OverlayKind::is_overlay(prev)
            // SAFETY: A stale `prev` just makes `GetWindow` return
            // `HWND(0)`.
            && unsafe { GetWindow(prev, GW_HWNDPREV) } == insert_after);

        (force || !is_settled).then_some(insert_after)
      }
      Stacking::InFront => {
        window_class::insert_in_front_point(self.hwnd(), anchor)
      }
    };

    if let Some(insert_after) = insert_after {
      tracing::debug!(
        "{} {:#x} restacked {} {:#x} (forced: {force}, was after {:#x}).",
        self.kind.label(),
        self.hwnd,
        self.stacking.label(),
        anchor.0,
        prev.0
      );
      // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
      unsafe {
        SetWindowPos(
          self.hwnd(),
          insert_after,
          0,
          0,
          0,
          0,
          SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_NOMOVE | SWP_NOSIZE,
        )
      }?;
    }

    self.anchor = anchor.0;
    Ok(())
  }

  /// Lets the window's visual tree show what is behind the window, with a
  /// host backdrop brush. Fails before Windows 11.
  pub(crate) fn enable_host_backdrop(&self) -> crate::Result<()> {
    let is_enabled = BOOL::from(true);

    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`, and the
    // attribute matches its documented `BOOL` size.
    unsafe {
      DwmSetWindowAttribute(
        self.hwnd(),
        DWMWA_USE_HOSTBACKDROPBRUSH,
        std::ptr::from_ref(&is_enabled).cast(),
        u32::try_from(std::mem::size_of::<BOOL>()).unwrap_or(4),
      )
    }
    .map_err(|err| {
      crate::Error::Platform(format!(
        "{} can't show what is behind it: {err}.",
        self.kind.label()
      ))
    })
  }

  /// Sets what DWM shows of a layered window on screen, from transparent
  /// (`0`) to opaque. Thumbnails of the window leave this alpha out, so at
  /// `0` they still draw it while the screen shows nothing.
  pub(crate) fn set_alpha(&self, alpha: u8) -> crate::Result<()> {
    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
    unsafe {
      SetLayeredWindowAttributes(self.hwnd(), None, alpha, LWA_ALPHA)
    }
    .map_err(|err| {
      crate::Error::Platform(format!(
        "{} alpha change failed: {err}.",
        self.kind.label()
      ))
    })
  }

  pub(crate) fn hide(&mut self) {
    if self.is_visible {
      tracing::debug!("{} {:#x} hidden.", self.kind.label(), self.hwnd);
    }
    self.is_visible = false;

    // SAFETY: `self.hwnd()` is valid for the lifetime of `self`.
    unsafe {
      let _ = ShowWindow(self.hwnd(), SW_HIDE);
    }
  }
}

/// Shows `show` at `rect` on its side of `anchor` and hides `hide` in one
/// `DeferWindowPos` transaction, which DWM takes as one window-state
/// update: no frame has both overlays or neither.
///
/// Falls back to showing, then hiding, one call at a time, which can
/// leave a frame with both rather than one with neither.
pub(crate) fn swap(
  show: &mut OverlayWindow,
  rect: &Rect,
  anchor: HWND,
  hide: &mut OverlayWindow,
) {
  let insert_after = show.insert_after(anchor);
  let mut show_flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
  if insert_after.is_none() {
    show_flags |= SWP_NOZORDER;
  }

  let swapped =
    DeferredPositions::begin(2).is_some_and(|mut transaction| {
      transaction.defer(
        show.hwnd(),
        insert_after.unwrap_or_default(),
        rect,
        show_flags,
      ) && transaction.defer(
        hide.hwnd(),
        HWND(0),
        &Rect::default(),
        SWP_NOACTIVATE
          | SWP_NOMOVE
          | SWP_NOSIZE
          | SWP_NOZORDER
          | SWP_HIDEWINDOW,
      ) && transaction.end()
    });

  if swapped {
    tracing::debug!(
      "{} {:#x} swapped in for {:#x}, {} {:#x}.",
      show.kind.label(),
      show.hwnd,
      hide.hwnd,
      show.stacking.label(),
      anchor.0
    );
    show.anchor = anchor.0;
    show.is_visible = true;
    hide.is_visible = false;
    return;
  }

  show.place(rect, anchor);
  hide.hide();
}

impl Drop for OverlayWindow {
  fn drop(&mut self) {
    // SAFETY: `self.hwnd()` is valid and `Drop` runs at most once.
    unsafe {
      let _ = DestroyWindow(self.hwnd());
    }
  }
}

/// An overlay window kept directly behind a managed window, or in front of
/// it ([`NativeBackdropOverlay`], [`NativeBorderOverlay`]), so the WM can
/// drive every kind through one generic path.
///
/// [`NativeBackdropOverlay`]: crate::NativeBackdropOverlay
/// [`NativeBorderOverlay`]: crate::NativeBorderOverlay
pub trait Overlay: Sized {
  /// Appearance settings, resolved from the user config.
  type Params: Copy;

  /// Creates the overlay for a window at `rect`, shown right by `anchor`
  /// -- the managed window, or its surrogate while one is active.
  fn create(
    rect: &Rect,
    params: Self::Params,
    anchor: HWND,
  ) -> crate::Result<Self>;

  /// Applies `params`; each setting is only re-applied when it changed.
  fn apply(&mut self, params: Self::Params) {
    self.apply_blend(StyleBlend::settled(params));
  }

  /// Applies a style partway through a transition, for animating between
  /// focus states rather than snapping.
  fn apply_blend(&mut self, blend: StyleBlend<Self::Params>);

  /// Queues a reposition into `batch` instead of an immediate
  /// `SetWindowPos`, so the overlay moves in the same DWM frame as its
  /// window and every other overlay/surrogate committed with it.
  ///
  /// Falls back to an immediate reposition when the overlay is hidden or
  /// `anchor` changed: the batch's `SWP_NOZORDER` flags carry neither the
  /// show bit nor a z-order move.
  fn defer_rect(
    &mut self,
    batch: &mut SurrogateBatch,
    rect: &Rect,
    anchor: HWND,
  );

  /// [`defer_rect`](Self::defer_rect), with the overlay cut off at the
  /// edges of `clip`, e.g. its window's monitor. Hides the overlay when
  /// none of it is inside.
  fn defer_clipped_rect(
    &mut self,
    batch: &mut SurrogateBatch,
    rect: &Rect,
    clip: &Rect,
    anchor: HWND,
  );

  /// Puts the overlay back right by `anchor` if it has drifted, without
  /// touching its rect. See [`OverlayWindow::sync_z_order`] for `force`.
  fn sync_z_order(
    &mut self,
    anchor: HWND,
    force: bool,
  ) -> crate::Result<()>;

  /// The window an overlay kept in front of its window rather than behind
  /// it was last placed by.
  fn front_anchor(&self) -> Option<HWND> {
    None
  }

  fn is_visible(&self) -> bool;

  /// Hides the overlay without destroying it.
  fn hide(&mut self);

  /// Its window, which a thumbnail of it is of.
  fn hwnd(&self) -> HWND;

  /// Where its window is while it tracks a window at `rect` with
  /// `params`.
  fn bounds(rect: &Rect, _params: &Self::Params) -> Rect {
    rect.clone()
  }
}

#[cfg(test)]
mod tests {
  use windows::Win32::UI::WindowsAndMessaging::{GetWindow, GW_HWNDPREV};

  use super::{OverlayKind, OverlayWindow, Stacking, HWND};
  use crate::{companion::is_above, platform_impl, window_class, Rect};

  /// A hidden overlay window off-screen, or `None` without an interactive
  /// window station.
  fn create(kind: OverlayKind) -> Option<OverlayWindow> {
    OverlayWindow::create(
      kind,
      &Rect::from_xy(-8000, 100, 400, 300),
      HWND(0),
    )
    .ok()
  }

  fn alpha(window: &OverlayWindow) -> Option<u8> {
    platform_impl::NativeWindow::new(window.hwnd().0)
      .layered_alpha()
      .ok()
      .flatten()
  }

  /// A border can be hidden by its alpha (see
  /// `NativeBorderOverlay::park`), so it starts out layered and opaque.
  #[test]
  fn border_window_takes_an_alpha() {
    let Some(window) = create(OverlayKind::Border) else {
      return;
    };
    assert_eq!(alpha(&window), Some(u8::MAX));

    assert!(window.set_alpha(0).is_ok());
    assert_eq!(alpha(&window), Some(0));
  }

  /// Raising a window, into the always-on-top band or not, puts it over
  /// the border kept in front of it, until that is synced.
  #[test]
  fn a_border_in_front_goes_back_over_its_window() -> crate::Result<()> {
    let (Some(window), Some(mut border)) = (
      create(OverlayKind::DropIndicator),
      create(OverlayKind::Border),
    ) else {
      return Ok(());
    };
    let anchor = window.hwnd();
    border.set_stacking(Stacking::InFront);
    assert!(border.place(&Rect::from_xy(-8000, 100, 400, 300), anchor));
    assert!(is_above(border.hwnd(), anchor));

    for topmost in [false, true] {
      window_class::raise_to_top_of_band(anchor, topmost)?;
      assert!(is_above(anchor, border.hwnd()));

      border.sync_z_order(anchor, false)?;
      assert!(is_above(border.hwnd(), anchor));
      assert_eq!(window_class::is_topmost(border.hwnd()), topmost);
    }

    Ok(())
  }

  /// However the dragged window was raised, and wherever its border is, a
  /// drop indicator's glass goes right behind it and its own overlays, but
  /// over the border the window below has in front of it.
  #[test]
  fn glass_goes_right_behind_the_dragged_window() -> crate::Result<()> {
    let (
      Some(below),
      Some(mut below_border),
      Some(dragged),
      Some(mut backdrop),
      Some(mut border),
      Some(mut glass),
    ) = (
      create(OverlayKind::DropIndicator),
      create(OverlayKind::Border),
      create(OverlayKind::DropIndicator),
      create(OverlayKind::Backdrop),
      create(OverlayKind::Border),
      create(OverlayKind::DropIndicatorGlass),
    )
    else {
      return Ok(());
    };
    let chrome = [backdrop.hwnd(), border.hwnd()];
    below_border.set_stacking(Stacking::InFront);

    for (stacking, topmost) in [
      (Stacking::Behind, false),
      (Stacking::Behind, true),
      (Stacking::InFront, false),
      (Stacking::InFront, true),
    ] {
      border.set_stacking(stacking);

      // Leaves the glass below both, and the lower one's border right
      // below the dragged one's overlays.
      window_class::raise_to_top_of_band(below.hwnd(), false)?;
      below_border.sync_z_order(below.hwnd(), false)?;
      window_class::raise_to_top_of_band(dragged.hwnd(), topmost)?;
      backdrop.sync_z_order(dragged.hwnd(), false)?;
      border.sync_z_order(dragged.hwnd(), false)?;

      let last = window_class::last_of_run(dragged.hwnd(), &chrome);
      match stacking {
        Stacking::Behind => assert!(chrome.contains(&last)),
        Stacking::InFront => assert_eq!(last, backdrop.hwnd()),
      }
      glass.sync_z_order(last, false)?;

      // SAFETY: Takes any handle.
      let prev = unsafe { GetWindow(glass.hwnd(), GW_HWNDPREV) };
      assert_eq!(prev, last);
      assert!(is_above(dragged.hwnd(), last));
      assert!(is_above(glass.hwnd(), below_border.hwnd()));
      assert!(is_above(below_border.hwnd(), below.hwnd()));
      assert_eq!(window_class::is_topmost(glass.hwnd()), topmost);

      // Settled: neither it nor the overlays make the other move.
      backdrop.sync_z_order(dragged.hwnd(), false)?;
      border.sync_z_order(dragged.hwnd(), false)?;
      assert_eq!(window_class::last_of_run(dragged.hwnd(), &chrome), last);
    }

    // Without overlays, right behind the window itself.
    assert_eq!(
      window_class::last_of_run(below.hwnd(), &chrome),
      below.hwnd()
    );

    Ok(())
  }

  #[test]
  fn backdrop_window_is_not_layered() {
    let Some(window) = create(OverlayKind::Backdrop) else {
      return;
    };
    assert_eq!(alpha(&window), None);
  }
}
