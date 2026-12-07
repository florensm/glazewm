//! DWM thumbnails: live copies of one window drawn on another, which every
//! stand-in, ring copy and overview preview the WM shows is made of.

use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::{
  Foundation::{HWND, RECT},
  Graphics::Dwm::{
    DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES,
    DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
  },
};

/// What a [`Thumbnail`] shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
  /// Part of the source window drawn, in its own coordinates, or `None`
  /// for all of it. Once set, DWM keeps a source: re-register to draw the
  /// whole window again.
  pub source: Option<RECT>,
  /// Where it is drawn on the destination window.
  pub dest: RECT,
  pub opacity: u8,
  pub visible: bool,
}

/// The [`Thumbnail::order`] of the next registration.
static NEXT_ORDER: AtomicU64 = AtomicU64::new(0);

/// The order the next thumbnail registered gets (see `Thumbnail::order`):
/// every one registered so far is below it.
pub(crate) fn next_order() -> u64 {
  NEXT_ORDER.load(Ordering::Relaxed)
}

/// A DWM thumbnail, unregistered on drop, which must come before its
/// destination window is destroyed.
///
/// Remembers what DWM shows, so each update sends only what changed and an
/// unchanged one costs nothing.
pub(crate) struct Thumbnail {
  handle: isize,
  order: u64,
  /// What it is asked to show.
  look: Look,
  /// What DWM has, which lags `look` while it stays hidden: moving or
  /// fading a hidden thumbnail is sent once it shows again.
  sent: Look,
  /// Whether it is kept hidden whatever `look` says, as the stand-in it
  /// belongs to is hidden on a window it shares (see `PeekSurface`).
  held: bool,
}

impl Thumbnail {
  /// Registers a thumbnail of `source` on `dest`, hidden until shown.
  /// Thumbnails stack in the order they are registered.
  pub fn register(dest: HWND, source: HWND) -> Option<Self> {
    Self::register_with(dest, source, Look::default())
  }

  /// Registers a thumbnail of `source` on `dest` showing `look` from its
  /// first frame. Fails for anything but two valid top-level windows, e.g.
  /// an elevated or UWP `source`.
  pub fn register_with(
    dest: HWND,
    source: HWND,
    look: Look,
  ) -> Option<Self> {
    Self::register_held(dest, source, look, false)
  }

  /// [`register_with`](Self::register_with), kept hidden from its first
  /// frame if `held` (see [`set_held`](Self::set_held)).
  pub fn register_held(
    dest: HWND,
    source: HWND,
    look: Look,
    held: bool,
  ) -> Option<Self> {
    // SAFETY: Registration fails for anything but two valid top-level
    // windows.
    let handle = unsafe { DwmRegisterThumbnail(dest, source) }.ok()?;
    let order = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
    let thumbnail = Self {
      handle,
      order,
      look,
      sent: look,
      held,
    };

    let mut flags = DWM_TNP_RECTDESTINATION
      | DWM_TNP_OPACITY
      | DWM_TNP_VISIBLE
      | DWM_TNP_SOURCECLIENTAREAONLY;
    if look.source.is_some() {
      flags |= DWM_TNP_RECTSOURCE;
    }
    thumbnail.apply(flags, &look).ok()?;

    Some(thumbnail)
  }

  /// What it shows, or would if not held or hidden.
  pub fn look(&self) -> &Look {
    &self.look
  }

  /// When it was registered, against every other thumbnail: one of two on
  /// a destination with the higher order is drawn over the other.
  pub fn order(&self) -> u64 {
    self.order
  }

  /// A second thumbnail of `source` on `dest` showing what this one does,
  /// registered held and so stacked above this one (see
  /// [`set_held`](Self::set_held)).
  pub fn held_anew(&self, dest: HWND, source: HWND) -> Option<Self> {
    Self::register_held(dest, source, self.look, true)
  }

  /// Keeps it hidden whatever its look says, or lets it show that again.
  pub fn set_held(&mut self, held: bool) {
    if self.held == held {
      return;
    }

    self.held = held;
    if self.look.visible {
      let _ = self.apply(DWM_TNP_VISIBLE, &self.look);
    }
  }

  /// Shows `look`, sending DWM only what differs from what it has, and
  /// nothing while it stays hidden.
  pub fn set(&mut self, look: Look) -> crate::Result<()> {
    let look = Look {
      source: look.source.or(self.look.source),
      ..look
    };

    if let Some(flags) = update_flags(&self.sent, &look, self.held) {
      if flags != 0 {
        self.apply(flags, &look)?;
      }
      self.sent = look;
    }
    self.look = look;
    Ok(())
  }

  /// Shows `source` (in the source window's coordinates) at `dest`.
  pub fn show(&mut self, source: RECT, dest: RECT) -> crate::Result<()> {
    self.set(Look {
      source: Some(source),
      dest,
      visible: true,
      ..self.look
    })
  }

  pub fn set_opacity(&mut self, opacity: u8) -> crate::Result<()> {
    self.set(Look {
      opacity,
      ..self.look
    })
  }

  pub fn hide(&mut self) {
    let _ = self.set(Look {
      visible: false,
      ..self.look
    });
  }

  /// Shows `source` at `dest`, cut to the part of `dest` inside `clip`, or
  /// hides the thumbnail when none is or `opacity` is 0.
  pub fn place(
    &mut self,
    source: RECT,
    dest: RECT,
    clip: &RECT,
    opacity: u8,
  ) {
    let Some((source, dest)) = clip_rects(source, dest, clip) else {
      self.hide();
      return;
    };

    let _ = self.set(Look {
      source: Some(source),
      dest,
      opacity,
      visible: opacity > 0,
    });
  }

  fn apply(&self, flags: u32, look: &Look) -> crate::Result<()> {
    let props = DWM_THUMBNAIL_PROPERTIES {
      dwFlags: flags,
      rcSource: look.source.unwrap_or_default(),
      rcDestination: look.dest,
      opacity: look.opacity,
      fVisible: (look.visible && !self.held).into(),
      fSourceClientAreaOnly: false.into(),
    };

    // SAFETY: `self.handle` stays registered until drop, and `props`
    // outlives the call.
    unsafe {
      DwmUpdateThumbnailProperties(self.handle, &raw const props)
    }?;
    Ok(())
  }
}

impl Drop for Thumbnail {
  fn drop(&mut self) {
    // SAFETY: Registered in `register_with` and unregistered only here.
    unsafe {
      let _ = DwmUnregisterThumbnail(self.handle);
    }
  }
}

/// What to send DWM for a thumbnail to show `look` where it has `sent`,
/// or `None` while it stays hidden, as nothing then shows of it.
///
/// Held, a change of visibility is only noted, for when it is let go.
fn update_flags(sent: &Look, look: &Look, held: bool) -> Option<u32> {
  if !sent.visible && !look.visible {
    return None;
  }

  let mut flags = 0;
  if look.source.is_some() && look.source != sent.source {
    flags |= DWM_TNP_RECTSOURCE;
  }
  if look.dest != sent.dest {
    flags |= DWM_TNP_RECTDESTINATION;
  }
  if look.opacity != sent.opacity {
    flags |= DWM_TNP_OPACITY;
  }
  if look.visible != sent.visible && !held {
    flags |= DWM_TNP_VISIBLE;
  }
  Some(flags)
}

/// `(source, dest)` cut to the part of `dest` inside `clip`, with `source`
/// cut in proportion. `None` when none of `dest` is inside.
///
/// DWM draws a thumbnail wherever its destination is, also past its host
/// window, so e.g. an overview card running off its monitor would show on
/// the one beside it.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn clip_rects(
  source: RECT,
  dest: RECT,
  clip: &RECT,
) -> Option<(RECT, RECT)> {
  let visible = RECT {
    left: dest.left.max(clip.left),
    top: dest.top.max(clip.top),
    right: dest.right.min(clip.right),
    bottom: dest.bottom.min(clip.bottom),
  };

  if visible.right <= visible.left || visible.bottom <= visible.top {
    return None;
  }

  if visible == dest {
    return Some((source, dest));
  }

  let scale_x = f64::from(source.right - source.left)
    / f64::from(dest.right - dest.left);
  let scale_y = f64::from(source.bottom - source.top)
    / f64::from(dest.bottom - dest.top);
  let scaled =
    |pixels: i32, scale: f64| (f64::from(pixels) * scale).round() as i32;

  let source = RECT {
    left: source.left + scaled(visible.left - dest.left, scale_x),
    top: source.top + scaled(visible.top - dest.top, scale_y),
    right: source.right - scaled(dest.right - visible.right, scale_x),
    bottom: source.bottom - scaled(dest.bottom - visible.bottom, scale_y),
  };

  Some((source, visible))
}

#[cfg(test)]
mod tests {
  use windows::Win32::{
    Foundation::RECT,
    Graphics::Dwm::{
      DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
      DWM_TNP_VISIBLE,
    },
  };

  use super::{clip_rects, update_flags, Look};

  fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
      left,
      top,
      right,
      bottom,
    }
  }

  #[test]
  fn inside_the_clip_is_left_as_is() {
    let clip = rect(0, 0, 1920, 1080);

    assert_eq!(
      clip_rects(rect(0, 0, 800, 600), rect(10, 10, 410, 310), &clip),
      Some((rect(0, 0, 800, 600), rect(10, 10, 410, 310)))
    );
  }

  #[test]
  fn past_the_clip_is_cut_with_its_source() {
    // Half-size: the 100 on-screen pixels past the right edge are 200 of
    // the source.
    let clip = rect(0, 0, 1920, 1080);

    assert_eq!(
      clip_rects(rect(0, 0, 800, 600), rect(1720, 0, 2120, 300), &clip),
      Some((rect(0, 0, 400, 600), rect(1720, 0, 1920, 300)))
    );
    assert_eq!(
      clip_rects(rect(0, 0, 800, 600), rect(-100, 900, 300, 1200), &clip),
      Some((rect(200, 0, 800, 360), rect(0, 900, 300, 1080)))
    );
  }

  #[test]
  fn wholly_outside_the_clip_shows_nothing() {
    let clip = rect(0, 0, 1920, 1080);

    assert_eq!(
      clip_rects(rect(0, 0, 800, 600), rect(1920, 0, 2320, 300), &clip),
      None
    );
  }

  fn look(left: i32, opacity: u8, visible: bool) -> Look {
    Look {
      source: Some(rect(0, 0, 800, 600)),
      dest: rect(left, 0, left + 400, 300),
      opacity,
      visible,
    }
  }

  /// Moving or fading a hidden thumbnail sends nothing; once it shows,
  /// everything it missed goes with it.
  #[test]
  fn a_hidden_thumbnail_is_sent_its_moves_once_it_shows() {
    let sent = look(0, 255, false);

    assert_eq!(update_flags(&sent, &look(50, 128, false), false), None);
    assert_eq!(
      update_flags(&sent, &look(50, 128, true), false),
      Some(DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE)
    );
  }

  /// Hiding one sends where it is with the hiding, and an unchanged one
  /// nothing.
  #[test]
  fn only_what_changed_is_sent() {
    let sent = look(0, 255, true);

    assert_eq!(update_flags(&sent, &sent, false), Some(0));
    assert_eq!(
      update_flags(&sent, &look(50, 255, false), false),
      Some(DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE)
    );
    assert_eq!(
      update_flags(
        &sent,
        &Look {
          source: Some(rect(0, 0, 400, 600)),
          ..sent
        },
        false
      ),
      Some(DWM_TNP_RECTSOURCE)
    );
  }

  /// Held, its visibility is only noted, while moves are still sent.
  #[test]
  fn held_its_visibility_is_only_noted() {
    let sent = look(0, 255, true);

    assert_eq!(
      update_flags(&sent, &look(50, 255, false), true),
      Some(DWM_TNP_RECTDESTINATION)
    );
  }
}
