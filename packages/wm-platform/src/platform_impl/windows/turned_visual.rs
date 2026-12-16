//! The visual a `TurnedStandIn` draws its window with: one sprite showing
//! the window's capture, placed and turned by a 4x4 matrix.

use windows::{
  core::ComInterface,
  Foundation::Numerics::{Matrix4x4, Vector2},
  Win32::{
    Foundation::HWND,
    System::WinRT::Composition::ICompositorDesktopInterop,
  },
  UI::Composition::{
    CompositionStretch, Desktop::DesktopWindowTarget, SpriteVisual,
  },
};

use super::{
  composition::with_composition_thread,
  window_capture::{CaptureAlpha, WindowCapture},
};

/// A window's capture on a sprite rooted on a window of the WM's own.
pub(crate) struct TurnedVisual {
  /// Binds the sprite to the window. Kept alive but never touched again:
  /// dropping it would unbind composition from the window.
  _target: DesktopWindowTarget,
  sprite: SpriteVisual,
  capture: WindowCapture,
}

impl TurnedVisual {
  /// Starts capturing `source` onto a hidden sprite rooted on `hwnd`,
  /// which must have been created with `WS_EX_NOREDIRECTIONBITMAP`.
  pub(crate) fn create(hwnd: HWND, source: HWND) -> crate::Result<Self> {
    let capture = WindowCapture::start(source, CaptureAlpha::Opaque)?;
    let surface = capture.surface().clone();
    let hwnd = hwnd.0;

    let (target, sprite) =
      with_composition_thread(move |compositor, _| {
        // SAFETY: `hwnd` is a valid, already-created top-level window.
        let target = unsafe {
          compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(HWND(hwnd), false)?
        };

        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        sprite.SetIsVisible(false)?;
        target.SetRoot(&sprite)?;

        Ok((target, sprite))
      })?;

    Ok(Self {
      _target: target,
      sprite,
      capture,
    })
  }

  /// Whether a frame of the window shows on the sprite.
  pub(crate) fn has_frame(&self) -> bool {
    self.capture.has_frame()
  }

  /// Shows the window `size` large, placed and turned by `matrix` within
  /// the window it is rooted on, at `opacity`.
  pub(crate) fn show(
    &self,
    size: (f32, f32),
    matrix: &[[f32; 4]; 4],
    opacity: f32,
  ) -> crate::Result<()> {
    self.sprite.SetSize(Vector2 {
      X: size.0,
      Y: size.1,
    })?;
    self.sprite.SetTransformMatrix(to_matrix4x4(matrix))?;
    self.sprite.SetOpacity(opacity.clamp(0.0, 1.0))?;
    self.sprite.SetIsVisible(true)?;
    Ok(())
  }
}

/// A row-major matrix, multiplying row vectors, as composition takes it.
pub(super) fn to_matrix4x4(m: &[[f32; 4]; 4]) -> Matrix4x4 {
  Matrix4x4 {
    M11: m[0][0],
    M12: m[0][1],
    M13: m[0][2],
    M14: m[0][3],
    M21: m[1][0],
    M22: m[1][1],
    M23: m[1][2],
    M24: m[1][3],
    M31: m[2][0],
    M32: m[2][1],
    M33: m[2][2],
    M34: m[2][3],
    M41: m[3][0],
    M42: m[3][1],
    M43: m[3][2],
    M44: m[3][3],
  }
}
