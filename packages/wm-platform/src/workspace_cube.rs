//! A workspace switch drawn as a turning cube, which DWM thumbnails can't
//! turn: each workspace on a face of its own, its wallpaper and its
//! windows from live captures (`Windows.Graphics.Capture`), on a
//! click-through topmost window over the monitor's working area.
//!
//! Captures' first frames come a few compositions after they start, so a
//! cube shows nothing until [`WorkspaceCube::is_ready`]: its caller holds
//! the switch until then.

use std::sync::OnceLock;

use windows::{
  core::{w, ComInterface},
  Foundation::Numerics::{Vector2, Vector3},
  Win32::{
    Foundation::HWND,
    System::WinRT::Composition::ICompositorDesktopInterop,
    UI::WindowsAndMessaging::{
      DestroyWindow, SetLayeredWindowAttributes, SetWindowPos,
      HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
      SWP_SHOWWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
      WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
      WS_EX_TRANSPARENT,
    },
  },
  UI::Composition::{
    CompositionStretch, ContainerVisual, Desktop::DesktopWindowTarget,
    SpriteVisual,
  },
};

pub use crate::cube_math::{CubeAxis, CubeTurn};
use crate::{
  cube_math::{face_matrices, face_shades},
  platform_impl::{
    composition::{
      overview_wallpaper_knobs, to_ui_color, with_composition_thread,
    },
    turned_visual::to_matrix4x4,
    wallpaper_surface,
    window_capture::{CaptureAlpha, WindowCapture},
  },
  window_class, Color, Rect,
};

const CLASS_NAME: windows::core::PCWSTR = w!("GlazeWM_WorkspaceCube");

/// Shown behind the cube where its faces leave the screen bare.
const BEHIND: Color = Color {
  r: 0,
  g: 0,
  b: 0,
  a: 255,
};

/// A window on a cube's face: its handle, and its visible frame on the
/// screen.
pub type CubeWindow = (crate::HWND, Rect);

/// A workspace switch drawn as a turning cube, over a monitor's working
/// area. Hidden until first placed.
pub struct WorkspaceCube {
  /// Dropped before `hwnd`, which it is rooted on.
  visuals: Option<CubeVisuals>,
  hwnd: isize,
  /// The working area's size.
  size: (f32, f32),
  is_shown: bool,
}

/// A cube's composition tree and the captures its faces show.
struct CubeVisuals {
  /// Binds the tree to the window. Kept alive but never touched again:
  /// dropping it would unbind composition from the window.
  _target: DesktopWindowTarget,
  /// The outgoing face, then the incoming one, each with the black laid
  /// over it as it turns away.
  faces: [(ContainerVisual, SpriteVisual); 2],
  captures: Vec<WindowCapture>,
}

impl WorkspaceCube {
  /// Starts capturing `outgoing`'s and `incoming`'s windows, each listed
  /// bottom first, for a cube over `area`, a monitor's working area.
  /// Windows that can't be captured are left off.
  pub fn create(
    area: &Rect,
    outgoing: &[CubeWindow],
    incoming: &[CubeWindow],
  ) -> crate::Result<Self> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    window_class::ensure_class_registered(
      &REGISTERED,
      CLASS_NAME,
      window_class::default_wnd_proc,
    );

    // Layered and transparent, so clicks and `WindowFromPoint` pass it.
    let hwnd = window_class::create_popup(
      CLASS_NAME,
      WS_EX_NOACTIVATE
        | WS_EX_TOOLWINDOW
        | WS_EX_TRANSPARENT
        | WS_EX_LAYERED
        | WS_EX_NOREDIRECTIONBITMAP
        | WS_EX_TOPMOST,
      area,
      "workspace cube",
    )?;

    let visuals = (|| {
      // SAFETY: `hwnd` was just created on this thread.
      unsafe {
        SetLayeredWindowAttributes(hwnd, None, u8::MAX, LWA_ALPHA)
      }?;
      CubeVisuals::create(hwnd, area, [outgoing, incoming])
    })();

    #[allow(clippy::cast_precision_loss)]
    let size = (area.width().max(1) as f32, area.height().max(1) as f32);
    match visuals {
      Ok(visuals) => Ok(Self {
        visuals: Some(visuals),
        hwnd: hwnd.0,
        size,
        is_shown: false,
      }),
      Err(err) => {
        // SAFETY: `hwnd` was created on this thread and nothing else
        // holds it.
        let _ = unsafe { DestroyWindow(hwnd) };
        Err(err)
      }
    }
  }

  /// Whether every window's capture has its first frame, or has failed,
  /// so placing it shows each window there is.
  #[must_use]
  pub fn is_ready(&self) -> bool {
    self.visuals.as_ref().is_some_and(|visuals| {
      visuals
        .captures
        .iter()
        .all(|capture| capture.has_frame() || capture.has_failed())
    })
  }

  /// Shows the cube `progress` of the way through `turn`: 0 the outgoing
  /// workspace flat, as it was, and 1 the incoming one, as it will be.
  pub fn place(&mut self, turn: CubeTurn, progress: f32) {
    let Some(visuals) = &self.visuals else {
      return;
    };
    if let Err(err) = visuals.place(turn, progress, self.size) {
      tracing::warn!("Failed to turn a workspace cube: {err}");
      return;
    }

    if !self.is_shown {
      self.is_shown = true;
      // SAFETY: `self.hwnd` is this cube's window until drop.
      let shown = unsafe {
        SetWindowPos(
          HWND(self.hwnd),
          HWND_TOPMOST,
          0,
          0,
          0,
          0,
          SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
      };
      if let Err(err) = shown {
        tracing::warn!("Failed to show a workspace cube: {err}");
      }
    }
  }
}

impl Drop for WorkspaceCube {
  fn drop(&mut self) {
    // Its visuals and captures go while the window they're rooted on is
    // still there.
    self.visuals = None;
    // SAFETY: `self.hwnd` is this cube's window, created on this thread.
    let _ = unsafe { DestroyWindow(HWND(self.hwnd)) };
  }
}

impl CubeVisuals {
  /// Two faces over `area`, each its wallpaper and `faces`' windows,
  /// rooted on `hwnd`, which must have been created with
  /// `WS_EX_NOREDIRECTIONBITMAP`.
  fn create(
    hwnd: HWND,
    area: &Rect,
    faces: [&[CubeWindow]; 2],
  ) -> crate::Result<Self> {
    // Started off the composition thread, which their waits would
    // re-enter (see `window_capture`).
    let mut captures = Vec::new();
    let mut placed = [Vec::new(), Vec::new()];
    for (windows, placed) in faces.iter().zip(&mut placed) {
      for (source, frame) in *windows {
        match WindowCapture::start_detached(
          *source,
          CaptureAlpha::Opaque,
          || {},
        ) {
          Ok(capture) => {
            placed.push((capture.surface().clone(), frame.clone()));
            captures.push(capture);
          }
          Err(err) => {
            tracing::debug!("A window is left off the cube: {err}");
          }
        }
      }
    }

    let (hwnd, area) = (hwnd.0, area.clone());
    let (target, faces) =
      with_composition_thread(move |compositor, _| {
        // SAFETY: `hwnd` is a valid, already-created top-level window.
        let target = unsafe {
          compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(HWND(hwnd), false)?
        };
        #[allow(clippy::cast_precision_loss)]
        let size = Vector2 {
          X: area.width() as f32,
          Y: area.height() as f32,
        };

        let root = compositor.CreateContainerVisual()?;
        root.SetSize(size)?;
        let behind = compositor.CreateSpriteVisual()?;
        behind.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        behind.SetBrush(
          &compositor.CreateColorBrushWithColor(to_ui_color(BEHIND))?,
        )?;
        root.Children()?.InsertAtTop(&behind)?;

        let make_face = |windows: &[(_, Rect)]| {
          let face = compositor.CreateContainerVisual()?;
          face.SetSize(size)?;
          // Windows reaching past the working area end at its edge.
          face.SetClip(&compositor.CreateInsetClip()?)?;
          let children = face.Children()?;

          let (wallpaper, _) = wallpaper_surface::crop_brush(
            &compositor,
            &area,
            overview_wallpaper_knobs(0.0),
            1.0,
          )?;
          let sprite = compositor.CreateSpriteVisual()?;
          sprite.SetBrush(&wallpaper)?;
          sprite.SetSize(size)?;
          children.InsertAtTop(&sprite)?;

          for (surface, frame) in windows {
            let brush =
              compositor.CreateSurfaceBrushWithSurface(surface)?;
            brush.SetStretch(CompositionStretch::Fill)?;
            let sprite = compositor.CreateSpriteVisual()?;
            sprite.SetBrush(&brush)?;
            #[allow(clippy::cast_precision_loss)]
            {
              sprite.SetOffset(Vector3 {
                X: (frame.left - area.left) as f32,
                Y: (frame.top - area.top) as f32,
                Z: 0.0,
              })?;
              sprite.SetSize(Vector2 {
                X: frame.width() as f32,
                Y: frame.height() as f32,
              })?;
            }
            children.InsertAtTop(&sprite)?;
          }

          let shade = compositor.CreateSpriteVisual()?;
          shade.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
          shade.SetBrush(
            &compositor.CreateColorBrushWithColor(to_ui_color(BEHIND))?,
          )?;
          shade.SetOpacity(0.0)?;
          children.InsertAtTop(&shade)?;

          root.Children()?.InsertAtTop(&face)?;
          Ok::<_, windows::core::Error>((face, shade))
        };
        let [outgoing, incoming] = placed;
        let faces = [make_face(&outgoing)?, make_face(&incoming)?];
        target.SetRoot(&root)?;
        Ok((target, faces))
      })?;

    Ok(Self {
      _target: target,
      faces,
      captures,
    })
  }

  fn place(
    &self,
    turn: CubeTurn,
    progress: f32,
    size: (f32, f32),
  ) -> crate::Result<()> {
    let matrices = face_matrices(turn, progress, size);
    let shades = face_shades(progress);
    for (((face, shade), matrix), darkness) in
      self.faces.iter().zip(&matrices).zip(shades)
    {
      face.SetTransformMatrix(to_matrix4x4(matrix))?;
      shade.SetOpacity(darkness)?;
    }
    Ok(())
  }
}
