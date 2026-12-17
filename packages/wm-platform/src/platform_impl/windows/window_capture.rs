//! Live captures of windows, drawn into composition surfaces, which
//! turned stand-ins and the overview show (see `turned_stand_in` and
//! `overview::thumbnail`).
//!
//! Each capture's frame pool is made on the composition thread, whose
//! dispatcher queue then delivers its frames there: each is drawn as it
//! arrives, with that thread's D2D device (see `graphics_device`), and
//! other threads only read whether one has been drawn yet, and its size.

use std::{
  sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
  },
  time::Duration,
};

use windows::{
  core::{factory, h, ComInterface, IInspectable, Interface},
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
        Common::{
          D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE,
          D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
          D2D_RECT_F,
        },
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
  UI::Composition::{
    CompositionDrawingSurface, CompositionPropertySet, Compositor,
  },
};

use super::{
  composition::{post_to_composition_thread, with_composition_thread},
  graphics_device::{with_graphics_device, GraphicsDevice},
};

/// Frames a pool buffers: one drawn while the next arrives.
const POOL_FRAMES: i32 = 2;

const PIXEL_FORMAT: DirectXPixelFormat =
  DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// How a capture's alpha is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureAlpha {
  /// Ignored: an app's window may carry zero alpha where it is opaque.
  Opaque,
  /// Kept, premultiplied, for a window of the WM's own that is
  /// see-through in places, e.g. a border overlay.
  Premultiplied,
}

impl CaptureAlpha {
  fn surface(self) -> DirectXAlphaMode {
    match self {
      Self::Opaque => DirectXAlphaMode::Ignore,
      Self::Premultiplied => DirectXAlphaMode::Premultiplied,
    }
  }

  fn bitmap(self) -> D2D1_ALPHA_MODE {
    match self {
      Self::Opaque => D2D1_ALPHA_MODE_IGNORE,
      Self::Premultiplied => D2D1_ALPHA_MODE_PREMULTIPLIED,
    }
  }
}

const TRANSPARENT: D2D1_COLOR_F = D2D1_COLOR_F {
  r: 0.0,
  g: 0.0,
  b: 0.0,
  a: 0.0,
};

/// How long `Ready` takes to rise once the first frame is drawn.
const READY_FADE: Duration = Duration::from_millis(150);

/// A window captured live into a surface, the capture border and cursor
/// left out. Stops on drop.
pub(crate) struct WindowCapture {
  surface: CompositionDrawingSurface,
  pool: Direct3D11CaptureFramePool,
  session: GraphicsCaptureSession,
  frame_arrived: EventRegistrationToken,
  /// Set once a frame drawn into `surface` has been committed.
  has_frame: Arc<AtomicBool>,
  /// The surface's size in pixels, packed by [`pack_size`]: the window's
  /// size as of the last frame drawn.
  size: Arc<AtomicU64>,
  /// Its `Ready` scalar rises from 0 to 1 once the first frame shows, for
  /// visuals to fade the capture in with.
  ready: CompositionPropertySet,
}

impl WindowCapture {
  /// Starts capturing `source`, into a surface of its size then, its alpha
  /// taken as `alpha` says. Fails for a window that can't be captured,
  /// e.g. a minimized one.
  pub(crate) fn start(
    source: HWND,
    alpha: CaptureAlpha,
  ) -> crate::Result<Self> {
    let source = source.0;

    with_composition_thread(move |compositor, _| {
      with_graphics_device(&compositor, |device| {
        Self::start_here(&compositor, device, HWND(source), alpha)
      })
    })
  }

  /// [`start`](Self::start), on the composition thread.
  fn start_here(
    compositor: &Compositor,
    device: &GraphicsDevice,
    source: HWND,
    alpha: CaptureAlpha,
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
      alpha.surface(),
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

    let ready = compositor.CreatePropertySet()?;
    ready.InsertScalar(h!("Ready"), 0.0)?;
    let shown = Shown {
      has_frame: Arc::new(AtomicBool::new(false)),
      size: Arc::new(AtomicU64::new(pack_size(size))),
      ready: ready.clone(),
    };
    let (has_frame, packed) =
      (shown.has_frame.clone(), shown.size.clone());
    let frame_arrived = pool.FrameArrived(&frame_handler(
      compositor.clone(),
      surface.clone(),
      size,
      alpha,
      shown,
    ))?;
    session.StartCapture()?;

    Ok(Self {
      surface,
      pool,
      session,
      frame_arrived,
      has_frame,
      size: packed,
      ready,
    })
  }

  pub(crate) fn surface(&self) -> &CompositionDrawingSurface {
    &self.surface
  }

  /// Whether a frame of the window shows on the surface.
  pub(crate) fn has_frame(&self) -> bool {
    self.has_frame.load(Ordering::Acquire)
  }

  /// The surface's size in pixels.
  pub(crate) fn size(&self) -> (i32, i32) {
    unpack_size(self.size.load(Ordering::Acquire))
  }

  /// Holds a `Ready` scalar, 0 until the first frame shows, then rising
  /// to 1 over [`READY_FADE`].
  pub(crate) fn ready(&self) -> &CompositionPropertySet {
    &self.ready
  }

  /// Sets `Ready` to 1 at once, e.g. for a capture whose first frame was
  /// waited for, so it shows without fading in.
  pub(crate) fn show_ready(&self) -> crate::Result<()> {
    self.ready.StopAnimation(h!("Ready"))?;
    self.ready.InsertScalar(h!("Ready"), 1.0)?;
    Ok(())
  }
}

/// What a capture's frames show other threads.
struct Shown {
  has_frame: Arc<AtomicBool>,
  size: Arc<AtomicU64>,
  ready: CompositionPropertySet,
}

#[allow(clippy::cast_sign_loss)]
fn pack_size(size: SizeInt32) -> u64 {
  (u64::from(size.Width as u32) << 32) | u64::from(size.Height as u32)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
fn unpack_size(packed: u64) -> (i32, i32) {
  ((packed >> 32) as u32 as i32, packed as u32 as i32)
}

impl Drop for WindowCapture {
  /// Stops the capture on the composition thread. The pool is bound to
  /// that thread's dispatcher queue, and closing or releasing it from
  /// another thread makes `CoreMessaging` fail fast (`0xe0464645`),
  /// taking the WM down.
  fn drop(&mut self) {
    let pool = self.pool.clone();
    let session = self.session.clone();
    let frame_arrived = self.frame_arrived;

    let posted = post_to_composition_thread(move || {
      let _ = pool.RemoveFrameArrived(frame_arrived);
      let _ = session.Close();
      let _ = pool.Close();
    });
    if let Err(err) = posted {
      tracing::warn!("Failed to stop a window capture: {err}");
    }
  }
}

/// Draws each frame arriving at a pool into `surface`, which takes the
/// window's size, and sets `has_frame` once the first has been committed.
fn frame_handler(
  compositor: Compositor,
  surface: CompositionDrawingSurface,
  size: SizeInt32,
  alpha: CaptureAlpha,
  shown: Shown,
) -> TypedEventHandler<Direct3D11CaptureFramePool, IInspectable> {
  let pool_size = Mutex::new(size);
  let is_marked = AtomicBool::new(false);

  TypedEventHandler::new(
    move |pool: &Option<Direct3D11CaptureFramePool>, _| {
      let Some(pool) = pool else {
        return Ok(());
      };
      let Ok(mut pool_size) = pool_size.lock() else {
        return Ok(());
      };

      match draw_next_frame(
        &compositor,
        pool,
        &surface,
        alpha,
        &mut pool_size,
      ) {
        Ok(Some(drawn)) => {
          shown.size.store(pack_size(drawn), Ordering::Release);
          if !is_marked.swap(true, Ordering::AcqRel) {
            mark_after_commit(&compositor, &shown);
          }
        }
        Ok(None) => {}
        Err(err) => tracing::debug!("Captured frame not drawn: {err}"),
      }
      Ok(())
    },
  )
}

/// Sets `has_frame` and starts `Ready` rising from the next turn of this
/// thread's queue: the compositor commits what this turn drew as it ends,
/// so a stand-in shown once `has_frame` is set never shows an empty
/// surface.
fn mark_after_commit(compositor: &Compositor, shown: &Shown) {
  let has_frame = shown.has_frame.clone();
  let (compositor, ready) = (compositor.clone(), shown.ready.clone());
  let handler = DispatcherQueueHandler::new(move || {
    // Started before `has_frame` is set, so a `show_ready` once it is
    // stops it rather than being undone by it.
    let faded =
      compositor.CreateScalarKeyFrameAnimation().and_then(|fade| {
        fade.InsertKeyFrame(1.0, 1.0)?;
        fade.SetDuration(READY_FADE.into())?;
        ready.StartAnimation(h!("Ready"), &fade)
      });
    if let Err(err) = faded {
      tracing::debug!("Capture can't fade in: {err}");
      let _ = ready.InsertScalar(h!("Ready"), 1.0);
    }
    has_frame.store(true, Ordering::Release);
    Ok(())
  });
  let queued = DispatcherQueue::GetForCurrentThread()
    .and_then(|queue| queue.TryEnqueue(&handler));
  if !matches!(queued, Ok(true)) {
    tracing::debug!("Couldn't queue the capture's first-frame mark.");
  }
}

/// Draws the newest frame of `pool`, if any, into `surface`, resized to
/// it, and makes the pool anew at the window's size when that changed, so
/// later frames aren't cut. Returns the size drawn, if one was.
fn draw_next_frame(
  compositor: &Compositor,
  pool: &Direct3D11CaptureFramePool,
  surface: &CompositionDrawingSurface,
  alpha: CaptureAlpha,
  pool_size: &mut SizeInt32,
) -> windows::core::Result<Option<SizeInt32>> {
  // No new frame comes back as a null result, reported as an error
  // carrying `S_OK`.
  let frame = match pool.TryGetNextFrame() {
    Ok(frame) if !frame.as_raw().is_null() => frame,
    Ok(_) => return Ok(None),
    Err(err) if err.code().is_ok() => return Ok(None),
    Err(err) => return Err(err),
  };
  let content = frame.ContentSize()?;
  let texture = frame.Surface()?;
  let held = texture.Description()?;
  // A window grown since the pool was made overflows its buffers: what
  // fits shows until the next frame, from the pool made anew below.
  let drawn = SizeInt32 {
    Width: content.Width.min(held.Width),
    Height: content.Height.min(held.Height),
  };
  if drawn.Width <= 0 || drawn.Height <= 0 {
    return Ok(None);
  }
  // SAFETY: A captured frame's surface is a DXGI surface.
  let source: IDXGISurface = unsafe {
    texture
      .cast::<IDirect3DDxgiInterfaceAccess>()?
      .GetInterface()?
  };

  with_graphics_device(compositor, |device| {
    let current = surface.SizeInt32()?;
    if current.Width != drawn.Width || current.Height != drawn.Height {
      surface.Resize(drawn)?;
    }
    draw_into(surface, &source, drawn, alpha)?;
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
  Ok(Some(drawn))
}

/// Draws the `frame_size` top-left of `source` over all of `surface`.
#[allow(clippy::cast_precision_loss)]
fn draw_into(
  surface: &CompositionDrawingSurface,
  source: &IDXGISurface,
  frame_size: SizeInt32,
  alpha: CaptureAlpha,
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
  let properties = D2D1_BITMAP_PROPERTIES1 {
    pixelFormat: D2D1_PIXEL_FORMAT {
      format: DXGI_FORMAT_B8G8R8A8_UNORM,
      alphaMode: alpha.bitmap(),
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
    // Drawn over, a see-through frame would keep what the last showed.
    if alpha == CaptureAlpha::Premultiplied {
      context.Clear(Some(&TRANSPARENT));
    }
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
