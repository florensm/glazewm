use wm_platform::{
  NativeBackdropOverlay, NativeBorderOverlay, Overlay, Rect, HWND,
};

/// A managed window's overlays, kept in one entry so they are created,
/// moved, hidden and destroyed together.
///
/// An overlay stays alive while its effect is configured for either focus
/// state, hidden while it isn't wanted, so a focus change re-shows it
/// instead of rebuilding it. See `sync_overlays`.
#[derive(Default)]
pub struct WindowOverlays {
  /// Blurred-wallpaper backdrop behind the window, which a window left
  /// semi-transparent by the `transparency` effect reads as frosted glass
  /// over. See `NativeBackdropOverlay`.
  pub backdrop: Option<NativeBackdropOverlay>,

  /// Self-drawn border ring around the window, a stand-in for the OS's
  /// `DWMWA_BORDER_COLOR`, which DWM thumbnails don't carry along. See
  /// `NativeBorderOverlay`.
  pub border: Option<NativeBorderOverlay>,
}

impl WindowOverlays {
  /// Whether the window has neither overlay.
  pub fn is_empty(&self) -> bool {
    self.backdrop.is_none() && self.border.is_none()
  }

  /// The overlays' own windows.
  pub fn hwnds(&self) -> impl Iterator<Item = HWND> + '_ {
    let backdrop = self.backdrop.as_ref().map(Overlay::hwnd);
    let border = self.border.as_ref().map(Overlay::hwnd);
    backdrop.into_iter().chain(border)
  }
}

/// Where a window's overlays go: the backdrop directly behind `anchor` at
/// `rect`, and the border right by `border_anchor` around `border_rect`.
pub struct OverlayPlacement {
  /// Window the overlays sit directly behind: the managed window, or its
  /// surrogate while one stands in for it.
  pub anchor: HWND,

  /// `anchor`, or the managed window for a border over its edge, which
  /// goes in front of it and not of a surrogate behind it.
  pub border_anchor: HWND,

  /// The window's rect, which the backdrop fills.
  pub rect: Rect,

  /// The rect the border goes around: `rect`, plus the tab bar of the
  /// window's stack where that is framed with it.
  pub border_rect: Rect,
}

impl OverlayPlacement {
  /// Placement with the border around `rect` itself, by `border_anchor`.
  pub fn new(anchor: HWND, border_anchor: HWND, rect: Rect) -> Self {
    Self {
      anchor,
      border_anchor,
      border_rect: rect.clone(),
      rect,
    }
  }
}
