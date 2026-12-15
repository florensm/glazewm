//! The DWM thumbnails the window overview is made of: live previews of
//! windows, and pictures drawn into cloaked windows of its own.

use std::sync::OnceLock;

use windows::{
  core::w,
  Win32::{
    Foundation::{BOOL, HWND, POINT, RECT},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK},
    UI::WindowsAndMessaging::{
      DestroyWindow, ShowWindow, SW_SHOWNOACTIVATE, WS_EX_LAYERED,
      WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    },
  },
};

use crate::{
  companion::Companion,
  dwm_thumbnail::Thumbnail,
  overview::{
    chrome::{draw_placeholder, PLACEHOLDER_SIZE},
    layout::{RectF, Tile},
  },
  surface::Surface,
  window_class, OverviewOverlay, OverviewOverlayKind, OverviewStyle,
  OverviewWindow, Rect,
};

/// Shown for a window whose frame can't be read, e.g. one being
/// destroyed.
pub(crate) const FALLBACK_FRAME: RECT = RECT {
  left: 0,
  top: 0,
  right: 1600,
  bottom: 1000,
};

/// Creates a cloaked layered window to draw a picture into: DWM keeps
/// composing it, so the overview can show it as a thumbnail.
fn create_picture_window() -> Option<HWND> {
  static REGISTERED: OnceLock<()> = OnceLock::new();
  window_class::ensure_class_registered(
    &REGISTERED,
    w!("GlazeWM_OverviewPicture"),
    window_class::default_wnd_proc,
  );

  let hwnd = window_class::create_popup(
    w!("GlazeWM_OverviewPicture"),
    WS_EX_LAYERED
      | WS_EX_TRANSPARENT
      | WS_EX_TOOLWINDOW
      | WS_EX_NOACTIVATE,
    &Rect::from_xy(0, 0, 1, 1),
    "overview picture",
  )
  .ok()?;

  // SAFETY: `hwnd` was just created, and the attribute matches its
  // documented `BOOL` size.
  unsafe {
    let cloak = BOOL::from(true);
    let _ = DwmSetWindowAttribute(
      hwnd,
      DWMWA_CLOAK,
      std::ptr::from_ref(&cloak).cast(),
      u32::try_from(std::mem::size_of::<BOOL>()).unwrap_or(4),
    );
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    Some(hwnd)
  }
}

/// A picture drawn into a cloaked window, shown as a thumbnail.
pub(crate) struct Picture {
  window: HWND,
  surface: Option<Surface>,
  thumbnail: Option<Thumbnail>,
}

impl Picture {
  pub fn new() -> Option<Self> {
    Some(Self {
      window: create_picture_window()?,
      surface: None,
      thumbnail: None,
    })
  }

  /// Size of what was drawn last.
  pub fn size(&self) -> (i32, i32) {
    self
      .surface
      .as_ref()
      .map_or((0, 0), |surface| (surface.width, surface.height))
  }

  /// Redraws the picture at `size` with `draw`.
  pub fn draw(
    &mut self,
    size: (i32, i32),
    draw: impl FnOnce(&mut Surface),
  ) {
    if self.size() != size {
      self.surface = Surface::new(size.0, size.1);
    }

    let Some(surface) = &mut self.surface else {
      return;
    };
    draw(surface);

    if let Err(err) = surface.show_on(self.window, POINT::default()) {
      tracing::warn!("Failed to draw an overview picture: {err}");
    }
  }

  /// Frees the picture's pixels, and the copy DWM keeps of its window's,
  /// until it is drawn again. Its window stays, as creating one is what
  /// reusing a picture saves.
  pub fn release(&mut self) {
    if self.surface.is_some() {
      self.draw((1, 1), |_| {});
    }
  }

  /// Registers it on `host`, above everything registered there so far.
  pub fn register(&mut self, host: HWND) {
    self.thumbnail = self.thumbnail_on(host);
  }

  /// A thumbnail of it on `host` for the caller to place, e.g. one of
  /// several showing parts of it.
  pub fn thumbnail_on(&self, host: HWND) -> Option<Thumbnail> {
    Thumbnail::register(host, self.window)
  }

  pub fn unregister(&mut self) {
    self.thumbnail = None;
  }

  /// Hands its thumbnail over to `retired`, still registered.
  pub fn retire(&mut self, retired: &mut Vec<Thumbnail>) {
    retired.extend(self.thumbnail.take());
  }

  pub fn is_registered(&self) -> bool {
    self.thumbnail.is_some()
  }

  pub fn hide(&mut self) {
    if let Some(thumbnail) = &mut self.thumbnail {
      thumbnail.hide();
    }
  }

  /// Shows the whole picture at `dest` on the overview, cut to `clip`.
  pub fn place(&mut self, dest: &RectF, clip: &RectF, opacity: f32) {
    let (width, height) = self.size();
    if let Some(thumbnail) = &mut self.thumbnail {
      thumbnail.place(
        RECT {
          right: width,
          bottom: height,
          ..Default::default()
        },
        to_win32(dest),
        &to_win32(clip),
        to_opacity(opacity),
      );
    }
  }
}

impl Drop for Picture {
  fn drop(&mut self) {
    self.thumbnail = None;

    // SAFETY: Created in `new` on this thread and destroyed once.
    unsafe {
      let _ = DestroyWindow(self.window);
    }
  }
}

/// A window's live preview on a card.
pub(crate) struct Preview {
  pub hwnd: isize,
  pub tile: Tile,

  /// Visible frame of the window, in its own coordinates.
  pub frame: RECT,

  /// What the thumbnail samples instead of the window, if anything.
  companion: Option<Companion>,

  pub thumbnail: Option<Thumbnail>,
  pub opacity: f32,

  /// Opacity of the window itself, from its `transparency` effect, which
  /// its overlays don't share.
  pub alpha: f32,

  /// Its window's backdrop and border, bottom to top, under it.
  overlays: Vec<OverlayPreview>,

  /// Of a tiling window, which never overlaps another.
  pub is_tiling: bool,

  /// Of a column scrolled out of view: there is no on-screen window for
  /// the zoom to start or end on, so it fades with the zoom instead.
  pub is_scrolled_off: bool,

  /// Where its window is on screen, which its tile shows.
  pub screen_rect: RectF,

  /// Shown instead of the window, which renders nothing to a thumbnail,
  /// e.g. while it is minimized.
  placeholder: Option<Placeholder>,
}

/// What the stacking of previews' thumbnails, registered in order,
/// depends on: which windows tile, never overlapping one another, and the
/// order of the rest, which show over them. Tiling windows trading places
/// leave it as it is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stacking {
  tiling: Vec<isize>,
  others: Vec<isize>,
}

impl Stacking {
  pub fn of<'a>(previews: impl IntoIterator<Item = &'a Preview>) -> Self {
    Self::new(
      previews
        .into_iter()
        .map(|preview| (preview.hwnd, preview.is_tiling)),
    )
  }

  /// Of windows `(hwnd, is_tiling)`, bottom to top.
  fn new(windows: impl IntoIterator<Item = (isize, bool)>) -> Self {
    let (tiling, others): (Vec<_>, Vec<_>) =
      windows.into_iter().partition(|(_, is_tiling)| *is_tiling);

    let mut tiling =
      tiling.into_iter().map(|(hwnd, _)| hwnd).collect::<Vec<_>>();
    tiling.sort_unstable();
    Self {
      tiling,
      others: others.into_iter().map(|(hwnd, _)| hwnd).collect(),
    }
  }
}

/// A small window with the app's icon in it, drawn in place of one that
/// renders nothing to a thumbnail.
struct Placeholder {
  picture: Picture,

  /// Title and size it is drawn with.
  drawn: Option<(String, (i32, i32))>,
}

/// One of a window's overlays, shown around its preview as it sits around
/// the window on screen.
struct OverlayPreview {
  overlay: OverviewOverlay,
  thumbnail: Option<Thumbnail>,
}

impl Preview {
  pub fn new(hwnd: isize, tile: Tile) -> Self {
    Self {
      hwnd,
      tile,
      frame: visible_frame(HWND(hwnd)).unwrap_or(FALLBACK_FRAME),
      companion: Companion::find(HWND(hwnd)),
      thumbnail: None,
      opacity: 1.0,
      alpha: 1.0,
      overlays: Vec::new(),
      is_tiling: false,
      is_scrolled_off: false,
      screen_rect: RectF::default(),
      placeholder: None,
    }
  }

  /// Shows a placeholder in place of the window when `shows`, e.g. while
  /// it is minimized. Returns whether that changed, which calls for
  /// registering the thumbnails anew.
  pub fn use_placeholder(&mut self, shows: bool) -> bool {
    if shows == self.placeholder.is_some() {
      return false;
    }

    self.placeholder = if shows {
      Picture::new().map(|picture| Placeholder {
        picture,
        drawn: None,
      })
    } else {
      None
    };
    true
  }

  /// Draws its placeholder, if it shows one, titled `title`, for a screen
  /// at `scale_factor`, unless it shows that already: no larger than
  /// `shown`, the pixel size it shows at, if known, so it is as sharp as
  /// it shows without taking more memory than that.
  pub fn draw_placeholder(
    &mut self,
    title: &str,
    scale_factor: f32,
    shown: Option<(f32, f32)>,
    style: &OverviewStyle,
    notify: (HWND, u32),
  ) {
    let Some(placeholder) = &mut self.placeholder else {
      return;
    };

    // In its window's proportions, so the icon isn't stretched.
    let (mut largest_w, mut largest_h) = (
      PLACEHOLDER_SIZE.0 * scale_factor,
      PLACEHOLDER_SIZE.1 * scale_factor,
    );
    if let Some((shown_w, shown_h)) = shown {
      largest_w = largest_w.min(shown_w.ceil().max(1.0));
      largest_h = largest_h.min(shown_h.ceil().max(1.0));
    }
    let (window_w, window_h) = (self.screen_rect.w, self.screen_rect.h);
    let (w, h) = if window_w > 0.0 && window_h > 0.0 {
      let fit = (largest_w / window_w).min(largest_h / window_h).min(1.0);
      (window_w * fit, window_h * fit)
    } else {
      (largest_w, largest_h)
    };
    #[allow(clippy::cast_possible_truncation)]
    let size = (w.ceil().max(1.0) as i32, h.ceil().max(1.0) as i32);
    if placeholder
      .drawn
      .as_ref()
      .is_some_and(|drawn| drawn.0 == title && drawn.1 == size)
    {
      return;
    }

    let hwnd = self.hwnd;
    placeholder.picture.draw(size, |surface| {
      draw_placeholder(surface, hwnd, title, scale_factor, style, notify);
    });
    placeholder.drawn = Some((title.to_string(), size));
  }

  /// Forgets what its placeholder shows, so it is drawn anew.
  pub fn forget_placeholder_drawn(&mut self) {
    if let Some(placeholder) = &mut self.placeholder {
      placeholder.drawn = None;
    }
  }

  /// Takes on how `window` looks and stacks: its opacity, overlays and
  /// whether it tiles. Returns whether it has other overlays, which calls
  /// for registering the thumbnails anew; the same ones shown or hidden,
  /// or reaching further, keep theirs.
  pub fn restyle(&mut self, window: &OverviewWindow) -> bool {
    self.alpha = f32::from(window.opacity) / f32::from(u8::MAX);
    self.is_tiling = window.is_tiling;

    let identity =
      |overlay: &OverviewOverlay| (overlay.hwnd, overlay.kind);
    let is_changed = self
      .overlays
      .iter()
      .map(|overlay| identity(&overlay.overlay))
      .ne(window.overlays.iter().map(identity));

    if is_changed {
      self.overlays = window
        .overlays
        .iter()
        .map(|overlay| OverlayPreview {
          overlay: *overlay,
          thumbnail: None,
        })
        .collect();
    } else {
      for (preview, overlay) in
        self.overlays.iter_mut().zip(&window.overlays)
      {
        preview.overlay = *overlay;
      }
    }
    is_changed
  }

  /// Whether its window shows a border of its own.
  pub fn has_border(&self) -> bool {
    self.overlays.iter().any(|overlay| {
      overlay.overlay.is_shown
        && overlay.overlay.kind == OverviewOverlayKind::Border
    })
  }

  /// Measures its window's frame again, e.g. after it was resized.
  pub fn refresh_frame(&mut self) {
    self.frame = visible_frame(HWND(self.hwnd)).unwrap_or(self.frame);
  }

  /// Its opacity on a card zoomed `openness` open.
  pub fn zoomed_opacity(&self, openness: f32) -> f32 {
    if self.is_scrolled_off {
      self.opacity * openness
    } else {
      self.opacity
    }
  }

  /// Whether it and all its overlays have a thumbnail.
  pub fn is_registered(&self) -> bool {
    match &self.placeholder {
      Some(placeholder) => placeholder.picture.is_registered(),
      None => {
        self.thumbnail.is_some()
          && self
            .overlays
            .iter()
            .all(|overlay| overlay.thumbnail.is_some())
      }
    }
  }

  /// Registers its overlays, then itself, on `host`, above everything
  /// registered there so far.
  pub fn register(&mut self, host: HWND) {
    if let Some(placeholder) = &mut self.placeholder {
      placeholder.picture.register(host);
      return;
    }

    for overlay in &mut self.overlays {
      overlay.thumbnail =
        Thumbnail::register(host, HWND(overlay.overlay.hwnd));
    }

    let source = self.companion.map_or(HWND(self.hwnd), Companion::hwnd);
    self.thumbnail = Thumbnail::register(host, source);
  }

  /// Hands its thumbnails over to `retired`, still registered.
  pub fn retire(&mut self, retired: &mut Vec<Thumbnail>) {
    retired.extend(self.thumbnail.take());
    for overlay in &mut self.overlays {
      retired.extend(overlay.thumbnail.take());
    }
    if let Some(placeholder) = &mut self.placeholder {
      placeholder.picture.retire(retired);
    }
  }

  pub fn hide(&mut self) {
    let overlays = self
      .overlays
      .iter_mut()
      .filter_map(|overlay| overlay.thumbnail.as_mut());

    for thumbnail in self.thumbnail.iter_mut().chain(overlays) {
      thumbnail.hide();
    }
    if let Some(placeholder) = &mut self.placeholder {
      placeholder.picture.hide();
    }
  }

  /// The part of the window its tile shows.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  fn source(&self) -> RECT {
    let (width, height) = (
      (self.frame.right - self.frame.left) as f32,
      (self.frame.bottom - self.frame.top) as f32,
    );
    let crop = self.tile.crop;

    RECT {
      left: self.frame.left + (crop.x * width).round() as i32,
      top: self.frame.top + (crop.y * height).round() as i32,
      right: self.frame.left + (crop.right() * width).round() as i32,
      bottom: self.frame.top + (crop.bottom() * height).round() as i32,
    }
  }

  /// Shows the preview at `dest` on the overview, with its overlays
  /// around it, cut to `clip`.
  pub fn place(&mut self, dest: &RectF, clip: &RectF, opacity: f32) {
    self.place_faded(dest, clip, opacity, 1.0);
  }

  /// `place`, its overlays shown at `overlays` of its opacity: hidden at
  /// `0`, which spares moving them.
  pub fn place_faded(
    &mut self,
    dest: &RectF,
    clip: &RectF,
    opacity: f32,
    overlays: f32,
  ) {
    if let Some(placeholder) = &mut self.placeholder {
      placeholder.picture.place(dest, clip, opacity * self.alpha);
      return;
    }

    let clip_rect = to_win32(clip);
    // Around the window as it lands on whole pixels, so rounding each on
    // its own doesn't shift the border against it from frame to frame.
    let snapped = RectF::from_rect(&dest.to_rect());

    for index in 0..self.overlays.len() {
      let overlay = &self.overlays[index].overlay;
      let mapped = self
        .overlay_rect(overlay, &snapped)
        .filter(|_| overlay.is_shown);
      let overlay = &mut self.overlays[index];
      let Some(thumbnail) = &mut overlay.thumbnail else {
        continue;
      };

      match mapped.filter(|_| opacity * overlays > 0.002) {
        Some((source, mapped)) => thumbnail.place(
          source,
          to_win32(&mapped),
          &clip_rect,
          to_opacity(opacity * overlays),
        ),
        None => thumbnail.hide(),
      }
    }

    let source = self.source();
    let (source, dest) = match self.companion {
      Some(companion) => companion.map_rects(source, to_win32(dest)),
      None => (source, to_win32(dest)),
    };

    if let Some(thumbnail) = &mut self.thumbnail {
      thumbnail.place(
        source,
        dest,
        &clip_rect,
        to_opacity(opacity * self.alpha),
      );
    }
  }

  /// `dest` grown to take in its overlays shown around it, e.g. the hole
  /// its card leaves for it.
  pub fn bounds(&self, dest: &RectF) -> RectF {
    self
      .overlays
      .iter()
      .filter(|overlay| overlay.overlay.is_shown)
      .filter_map(|overlay| self.overlay_rect(&overlay.overlay, dest))
      .fold(*dest, |bounds, (_, rect)| bounds.union(&rect))
  }

  /// Where `overlay` shows with the window shown at `dest`, and the part
  /// of the overlay's window to show there.
  fn overlay_rect(
    &self,
    overlay: &OverviewOverlay,
    dest: &RectF,
  ) -> Option<(RECT, RectF)> {
    around(&self.screen_rect, &self.tile.crop, overlay.outset, dest)
  }
}

/// Where an overlay reaching `outset` (left, top, right, bottom) past a
/// window at `screen` shows, the part `crop` of that window showing at
/// `dest`: scaled and offset as the window is. Also returns the part of
/// the overlay's window to show there: all of it.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn around(
  screen: &RectF,
  crop: &RectF,
  outset: [i32; 4],
  dest: &RectF,
) -> Option<(RECT, RectF)> {
  // The part of the window `dest` shows, on screen.
  let shown = RectF::new(
    screen.x + crop.x * screen.w,
    screen.y + crop.y * screen.h,
    crop.w * screen.w,
    crop.h * screen.h,
  );
  if shown.w <= 0.0 || shown.h <= 0.0 {
    return None;
  }

  let [left, top, right, bottom] = outset.map(|px| px as f32);
  let on_screen = RectF::new(
    screen.x - left,
    screen.y - top,
    screen.w + left + right,
    screen.h + top + bottom,
  );
  let (scale_x, scale_y) = (dest.w / shown.w, dest.h / shown.h);

  let source = RECT {
    right: on_screen.w.round() as i32,
    bottom: on_screen.h.round() as i32,
    ..Default::default()
  };
  let rect = RectF::new(
    dest.x + (on_screen.x - shown.x) * scale_x,
    dest.y + (on_screen.y - shown.y) * scale_y,
    on_screen.w * scale_x,
    on_screen.h * scale_y,
  );

  Some((source, rect))
}

/// `hwnd`'s visible frame, without its invisible resize borders, in the
/// window's own coordinates.
pub(crate) fn visible_frame(hwnd: HWND) -> Option<RECT> {
  let (bounds, frame) = window_class::bounds_and_frame(hwnd)?;

  let visible = RECT {
    left: frame.left - bounds.left,
    top: frame.top - bounds.top,
    right: frame.right - bounds.left,
    bottom: frame.bottom - bounds.top,
  };

  (visible.right > visible.left && visible.bottom > visible.top)
    .then_some(visible)
}

/// `hwnd`'s visible frame on screen.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn visible_frame_on_screen(hwnd: HWND) -> Option<RectF> {
  let (_, frame) = window_class::bounds_and_frame(hwnd)?;

  (frame.right > frame.left && frame.bottom > frame.top).then(|| {
    RectF::new(
      frame.left as f32,
      frame.top as f32,
      (frame.right - frame.left) as f32,
      (frame.bottom - frame.top) as f32,
    )
  })
}

pub(crate) fn to_win32(rect: &RectF) -> RECT {
  let rect = rect.to_rect();
  RECT {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
  }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn to_opacity(opacity: f32) -> u8 {
  (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
  use windows::Win32::Foundation::RECT;

  use super::{around, Stacking};
  use crate::overview::layout::RectF;

  fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
      left,
      top,
      right,
      bottom,
    }
  }
  #[test]
  fn an_overlay_shows_around_its_window_as_scaled() {
    let screen = RectF::new(100.0, 100.0, 800.0, 600.0);
    let whole = RectF::new(0.0, 0.0, 1.0, 1.0);
    let dest = RectF::new(10.0, 20.0, 200.0, 150.0);

    let (source, shown) =
      around(&screen, &whole, [10, 20, 10, 0], &dest).expect("shown");
    assert_eq!(source, rect(0, 0, 820, 620));
    assert_eq!(shown, RectF::new(7.5, 15.0, 205.0, 155.0));

    // A backdrop covers the window exactly.
    assert_eq!(
      around(&screen, &whole, [0; 4], &dest).map(|(_, shown)| shown),
      Some(dest)
    );
  }

  #[test]
  fn an_overlay_follows_the_part_of_its_window_shown() {
    // Its right half shown, twice as large.
    let screen = RectF::new(0.0, 0.0, 400.0, 200.0);
    let crop = RectF::new(0.5, 0.0, 0.5, 1.0);
    let dest = RectF::new(0.0, 0.0, 400.0, 400.0);

    let (_, shown) =
      around(&screen, &crop, [5, 5, 5, 5], &dest).expect("shown");
    assert_eq!(shown, RectF::new(-410.0, -10.0, 820.0, 420.0));

    let nothing = RectF::new(0.0, 0.0, 0.0, 1.0);
    assert_eq!(around(&screen, &nothing, [0; 4], &dest), None);
  }

  #[test]
  fn tiling_windows_trading_places_keep_the_stacking() {
    let tiling = |hwnd| (hwnd, true);
    let floating = |hwnd| (hwnd, false);
    let before =
      Stacking::new([tiling(1), tiling(2), floating(3), floating(4)]);

    assert_eq!(
      Stacking::new([tiling(2), tiling(1), floating(3), floating(4)]),
      before
    );
    for (after, why) in [
      (
        vec![tiling(1), tiling(2), floating(4), floating(3)],
        "swapped",
      ),
      (
        vec![tiling(1), floating(2), floating(3), floating(4)],
        "floated",
      ),
      (vec![tiling(1), tiling(2), floating(3)], "gone"),
      (
        vec![tiling(1), tiling(2), tiling(5), floating(3), floating(4)],
        "came",
      ),
    ] {
      assert_ne!(Stacking::new(after), before, "{why}");
    }
  }
}
