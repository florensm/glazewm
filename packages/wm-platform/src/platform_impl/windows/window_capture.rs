//! Live captures of windows, drawn into composition surfaces, which
//! turned stand-ins show (see `turned_stand_in`).
//!
//! Each capture's frame pool is made on the composition thread, whose
//! dispatcher queue then delivers its frames there: each is drawn as it
//! arrives, with that thread's D2D device (see `graphics_device`), and
//! the WM's thread only reads whether one has been drawn yet.

use std::sync::{
  atomic::{AtomicBool, Ordering},
  Arc, Mutex,
};

use windows::{
  core::{factory, ComInterface, IInspectable, Interface},
  Foundation::{EventRegistrationToken, TypedEventHandler},
  Graphics::{
    Capture::{
      Direct3D11CaptureFramePool, GraphicsCaptureItem,
      GraphicsCaptureSession,
    },
    DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    SizeInt32,
  },
  System::{DispatcherQueue, DispatcherQueueHandler},
  Win32::{
    Foundation::{HWND, POINT},
    Graphics::{
      Direct2D::{
        Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT, D2D_RECT_F},
        ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE,
        D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_LINEAR,
      },
      Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGISurface},
    },
    System::WinRT::{
      Composition::ICompositionDrawingSurfaceInterop,
      Direct3D11::IDirect3DDxgiInterfaceAccess,
      Graphics::Capture::IGraphicsCaptureItemInterop,
    },
  },
  UI::Composition::{CompositionDrawingSurface, Compositor},
};

use super::{
  composition::with_composition_thread,
  graphics_device::{with_graphics_device, GraphicsDevice},
};

/// Frames a pool buffers: one drawn while the next arrives.
const POOL_FRAMES: i32 = 2;

const PIXEL_FORMAT: DirectXPixelFormat =
  DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// A window captured live into a surface, the capture border and cursor
/// left out. Stops on drop.
pub(crate) struct WindowCapture {
  surface: CompositionDrawingSurface,
  pool: Direct3D11CaptureFramePool,
  session: GraphicsCaptureSession,
  frame_arrived: EventRegistrationToken,
  /// Set once a frame drawn into `surface` has been committed.
  has_frame: Arc<AtomicBool>,
}

impl WindowCapture {
  /// Starts capturing `source`, into a surface of its size then. Fails
  /// for a window that can't be captured, e.g. a minimized one.
  pub(crate) fn start(source: HWND) -> crate::Result<Self> {
    let source = source.0;

    with_composition_thread(move |compositor, _| {
      with_graphics_device(&compositor, |device| {
        Self::start_here(&compositor, device, HWND(source))
      })
    })
  }

  /// [`start`](Self::start), on the composition thread.
  fn start_here(
    compositor: &Compositor,
    device: &GraphicsDevice,
    source: HWND,
  ) -> windows::core::Result<Self> {
    let interop =
      factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: `source` is a window handle; a stale one fails the call.
    let item: GraphicsCaptureItem =
      unsafe { interop.CreateForWindow(source)? };
    let size = item.Size()?;

    let surface = device.composition.CreateDrawingSurface2(
      size,
      PIXEL_FORMAT,
      DirectXAlphaMode::Ignore,
    )?;
    // Not free-threaded: frames arrive on this thread, through its
    // dispatcher queue.
    let pool = Direct3D11CaptureFramePool::Create(
      &device.direct3d()?,
      PIXEL_FORMAT,
      POOL_FRAMES,
      size,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    // Both only on Windows 11; the border stays on Windows 10.
    if let Err(err) = session.SetIsBorderRequired(false) {
      tracing::debug!("Capture border can't be turned off: {err}");
    }
    let _ = session.SetIsCursorCaptureEnabled(false);

    let has_frame = Arc::new(AtomicBool::new(false));
    let frame_arrived = pool.FrameArrived(&frame_handler(
      compositor.clone(),
      surface.clone(),
      size,
      has_frame.clone(),
    ))?;
    session.StartCapture()?;

    Ok(Self {
      surface,
      pool,
      session,
      frame_arrived,
      has_frame,
    })
  }

  pub(crate) fn surface(&self) -> &CompositionDrawingSurface {
    &self.surface
  }

  /// Whether a frame of the window shows on the surface.
  pub(crate) fn has_frame(&self) -> bool {
    self.has_frame.load(Ordering::Acquire)
  }
}

impl Drop for WindowCapture {
  fn drop(&mut self) {
    let _ = self.pool.RemoveFrameArrived(self.frame_arrived);
    let _ = self.session.Close();
    let _ = self.pool.Close();
  }
}

/// Draws each frame arriving at a pool into `surface`, stretched over it,
/// and sets `has_frame` once the first has been committed.
fn frame_handler(
  compositor: Compositor,
  surface: CompositionDrawingSurface,
  size: SizeInt32,
  has_frame: Arc<AtomicBool>,
) -> TypedEventHandler<Direct3D11CaptureFramePool, IInspectable> {
  let pool_size = Mutex::new(size);

  TypedEventHandler::new(
    move |pool: &Option<Direct3D11CaptureFramePool>, _| {
      let Some(pool) = pool else {
        return Ok(());
      };
      let Ok(mut pool_size) = pool_size.lock() else {
        return Ok(());
      };

      match draw_next_frame(&compositor, pool, &surface, &mut pool_size) {
        Ok(true) if !has_frame.load(Ordering::Acquire) => {
          mark_after_commit(has_frame.clone());
        }
        Ok(_) => {}
        Err(err) => tracing::debug!("Captured frame not drawn: {err}"),
      }
      Ok(())
    },
  )
}

/// Sets `has_frame` from the next turn of this thread's queue: the
/// compositor commits what this turn drew as it ends, so a stand-in shown
/// once `has_frame` is set never shows an empty surface.
fn mark_after_commit(has_frame: Arc<AtomicBool>) {
  let handler = DispatcherQueueHandler::new(move || {
    has_frame.store(true, Ordering::Release);
    Ok(())
  });
  let queued = DispatcherQueue::GetForCurrentThread()
    .and_then(|queue| queue.TryEnqueue(&handler));
  if !matches!(queued, Ok(true)) {
    tracing::debug!("Couldn't queue the capture's first-frame mark.");
  }
}

/// Draws the newest frame of `pool`, if any, into `surface`, and makes
/// the pool anew at the window's size when that changed, so later frames
/// aren't cut. Returns whether one was drawn.
fn draw_next_frame(
  compositor: &Compositor,
  pool: &Direct3D11CaptureFramePool,
  surface: &CompositionDrawingSurface,
  pool_size: &mut SizeInt32,
) -> windows::core::Result<bool> {
  // No new frame comes back as a null result, reported as an error
  // carrying `S_OK`.
  let frame = match pool.TryGetNextFrame() {
    Ok(frame) if !frame.as_raw().is_null() => frame,
    Ok(_) => return Ok(false),
    Err(err) if err.code().is_ok() => return Ok(false),
    Err(err) => return Err(err),
  };
  let content = frame.ContentSize()?;
  // SAFETY: A captured frame's surface is a DXGI surface.
  let source: IDXGISurface = unsafe {
    frame
      .Surface()?
      .cast::<IDirect3DDxgiInterfaceAccess>()?
      .GetInterface()?
  };

  with_graphics_device(compositor, |device| {
    draw_into(surface, &source, content)?;
    let is_resized = content.Width != pool_size.Width
      || content.Height != pool_size.Height;
    if is_resized && content.Width > 0 && content.Height > 0 {
      pool.Recreate(
        &device.direct3d()?,
        PIXEL_FORMAT,
        POOL_FRAMES,
        content,
      )?;
      *pool_size = content;
    }
    Ok(())
  })?;
  Ok(true)
}

/// Draws the `frame_size` top-left of `source` over all of `surface`.
#[allow(clippy::cast_precision_loss)]
fn draw_into(
  surface: &CompositionDrawingSurface,
  source: &IDXGISurface,
  frame_size: SizeInt32,
) -> windows::core::Result<()> {
  let size = surface.SizeInt32()?;
  let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
  let mut origin = POINT::default();

  // SAFETY: `interop` wraps a live surface; `origin` outlives the call,
  // and the requested interface is the one `BeginDraw` documents.
  let context: ID2D1DeviceContext =
    unsafe { interop.BeginDraw(None, &raw mut origin) }?;

  let (left, top) = (origin.x as f32, origin.y as f32);
  let destination = D2D_RECT_F {
    left,
    top,
    right: left + size.Width as f32,
    bottom: top + size.Height as f32,
  };
  let cut = D2D_RECT_F {
    left: 0.0,
    top: 0.0,
    right: frame_size.Width.max(1) as f32,
    bottom: frame_size.Height.max(1) as f32,
  };
  // Captured frames may carry zero alpha where the window is opaque.
  let properties = D2D1_BITMAP_PROPERTIES1 {
    pixelFormat: D2D1_PIXEL_FORMAT {
      format: DXGI_FORMAT_B8G8R8A8_UNORM,
      alphaMode: D2D1_ALPHA_MODE_IGNORE,
    },
    dpiX: 96.0,
    dpiY: 96.0,
    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
    colorContext: std::mem::ManuallyDrop::new(None),
  };

  // SAFETY: `context` is the live context `BeginDraw` returned, drawing
  // only into this surface's part of its atlas; `source` is on the same
  // device. Pinned to 96 DPI, a DIP is a pixel.
  let drawn = unsafe {
    context.SetDpi(96.0, 96.0);
    context
      .CreateBitmapFromDxgiSurface(source, Some(&raw const properties))
      .map(|bitmap| {
        context.DrawBitmap2(
          &bitmap,
          Some(&raw const destination),
          1.0,
          D2D1_INTERPOLATION_MODE_LINEAR,
          Some(&raw const cut),
          None,
        );
      })
  };

  // SAFETY: Paired with the `BeginDraw` above, and must run even when the
  // draw failed: an open surface would wedge every later draw.
  let ended = unsafe { interop.EndDraw() };
  ended.and(drawn)
}
