//! Live captures of windows, drawn into composition surfaces, which
//! turned stand-ins and the overview show (see `turned_stand_in` and
//! `overview::thumbnail`).
//!
//! Capture objects are made and closed on a thread of their own in the
//! multithreaded apartment, and their pools are free-threaded. Made on
//! the composition thread, the capture classes' calls cross apartments,
//! and the wait for them dispatches that thread's queue re-entrantly,
//! which makes `CoreMessaging` fail fast (`0xe0464645`). Each frame is
//! drawn on the composition thread, with its D2D device (see
//! `graphics_device`); other threads only read whether one has been drawn
//! yet, and its size.

use std::{
  sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc, Arc, Mutex, OnceLock,
  },
  thread,
  time::Duration,
};

use windows::{
  core::{factory, h, ComInterface, IInspectable, Interface},
  Foundation::{EventRegistrationToken, TypedEventHandler},
  Graphics::{
    Capture::{
      Direct3D11CaptureFrame, Direct3D11CaptureFramePool,
      GraphicsCaptureItem, GraphicsCaptureSession,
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
      Dxgi::{
        Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice, IDXGISurface,
      },
    },
    System::{
      Com::{CoInitializeEx, COINIT_MULTITHREADED},
      WinRT::{
        Composition::ICompositionDrawingSurfaceInterop,
        Direct3D11::IDirect3DDxgiInterfaceAccess,
        Graphics::Capture::IGraphicsCaptureItemInterop,
      },
    },
  },
  UI::Composition::{
    CompositionDrawingSurface, CompositionPropertySet, Compositor,
  },
};

use super::{
  composition::{post_to_composition_thread, with_composition_thread},
  graphics_device::{direct3d_of, with_graphics_device},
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
  /// Set on the capture thread once the capture runs.
  running: Arc<Mutex<Option<Running>>>,
  /// Set if a capture started without waiting turned out to fail.
  has_failed: Arc<AtomicBool>,
  /// Set once a frame drawn into `surface` has been committed.
  has_frame: Arc<AtomicBool>,
  /// The surface's size in pixels, packed by [`pack_size`]: the window's
  /// size as of the last frame drawn.
  size: Arc<AtomicU64>,
  /// Its `Ready` scalar rises from 0 to 1 once the first frame shows, for
  /// visuals to fade the capture in with.
  ready: CompositionPropertySet,
}

/// A running capture's objects, closed on the capture thread.
struct Running {
  pool: Direct3D11CaptureFramePool,
  session: GraphicsCaptureSession,
  frame_arrived: EventRegistrationToken,
}

impl WindowCapture {
  /// Starts capturing `source`, its alpha taken as `alpha` says. Fails
  /// for a window that can't be captured, e.g. a minimized one.
  pub(crate) fn start(
    source: HWND,
    alpha: CaptureAlpha,
  ) -> crate::Result<Self> {
    let (capture, dxgi, drawing) = Self::prepare(alpha)?;
    let source = source.0;
    let running = run_on_capture_thread(move || {
      Self::start_capture(HWND(source), &dxgi, drawing)
    })?;
    *lock(&capture.running) = Some(running);
    Ok(capture)
  }

  /// Starts capturing `source` like `start`, without waiting for the
  /// capture classes, which can take tens of milliseconds a window (more
  /// for a window whose app hangs). Its surface stays empty until the
  /// capture runs; if it fails, `has_failed` turns true and `on_failed`
  /// runs, on the capture thread.
  pub(crate) fn start_detached(
    source: HWND,
    alpha: CaptureAlpha,
    on_failed: impl FnOnce() + Send + 'static,
  ) -> crate::Result<Self> {
    let (capture, dxgi, drawing) = Self::prepare(alpha)?;
    let source = source.0;
    let (running, has_failed) =
      (capture.running.clone(), capture.has_failed.clone());
    // A drop's stop is queued after this, so it finds the capture.
    let is_queued = post_to_capture_thread(move || {
      match Self::start_capture(HWND(source), &dxgi, drawing) {
        Ok(started) => *lock(&running) = Some(started),
        Err(err) => {
          tracing::debug!("Can't capture window {source:#x}: {err}");
          has_failed.store(true, Ordering::Release);
          on_failed();
        }
      }
    });
    if !is_queued {
      return Err(crate::Error::Platform(
        "Capture thread unavailable.".to_string(),
      ));
    }
    Ok(capture)
  }

  /// Its surface, sized by its first frame, and what drawing frames into
  /// it needs.
  fn prepare(
    alpha: CaptureAlpha,
  ) -> crate::Result<(Self, IDXGIDevice, Drawing)> {
    let (compositor, surface, ready, dxgi) =
      with_composition_thread(move |compositor, _| {
        with_graphics_device(&compositor, |device| {
          let surface = device.composition.CreateDrawingSurface2(
            SizeInt32 {
              Width: 1,
              Height: 1,
            },
            PIXEL_FORMAT,
            alpha.surface(),
          )?;
          let ready = compositor.CreatePropertySet()?;
          ready.InsertScalar(h!("Ready"), 0.0)?;
          Ok((compositor.clone(), surface, ready, device.dxgi()?))
        })
      })?;

    let shown = Shown {
      has_frame: Arc::new(AtomicBool::new(false)),
      size: Arc::new(AtomicU64::new(0)),
      ready: ready.clone(),
    };
    let capture = Self {
      surface: surface.clone(),
      running: Arc::new(Mutex::new(None)),
      has_failed: Arc::new(AtomicBool::new(false)),
      has_frame: shown.has_frame.clone(),
      size: shown.size.clone(),
      ready,
    };
    let drawing = Drawing {
      compositor,
      surface,
      alpha,
      shown,
      is_marked: Arc::new(AtomicBool::new(false)),
    };
    Ok((capture, dxgi, drawing))
  }

  /// Makes and starts the capture, on the capture thread.
  fn start_capture(
    source: HWND,
    dxgi: &IDXGIDevice,
    drawing: Drawing,
  ) -> windows::core::Result<Running> {
    let interop =
      factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: `source` is a window handle; a stale one fails the call.
    let item: GraphicsCaptureItem =
      unsafe { interop.CreateForWindow(source)? };
    let size = item.Size()?;
    drawing.shown.size.store(pack_size(size), Ordering::Release);

    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
      &direct3d_of(dxgi)?,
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

    let frame_arrived =
      pool.FrameArrived(&frame_handler(dxgi.clone(), size, drawing))?;
    session.StartCapture()?;
    Ok(Running {
      pool,
      session,
      frame_arrived,
    })
  }

  pub(crate) fn surface(&self) -> &CompositionDrawingSurface {
    &self.surface
  }

  /// Whether a capture started by `start_detached` failed.
  pub(crate) fn has_failed(&self) -> bool {
    self.has_failed.load(Ordering::Acquire)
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
#[derive(Clone)]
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
  /// Stops the capture on the capture thread, so the composition thread
  /// never waits on the capture classes.
  fn drop(&mut self) {
    let running = self.running.clone();
    let is_queued = post_to_capture_thread(move || {
      if let Some(running) = lock(&running).take() {
        let _ = running.pool.RemoveFrameArrived(running.frame_arrived);
        let _ = running.session.Close();
        let _ = running.pool.Close();
      }
    });
    if !is_queued {
      tracing::warn!(
        "Capture thread unavailable; a capture is left running."
      );
    }
  }
}

/// Locks `running`, a poisoned lock still holding the capture.
fn lock(
  running: &Mutex<Option<Running>>,
) -> std::sync::MutexGuard<'_, Option<Running>> {
  running
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What drawing a capture's frames needs, on the composition thread.
#[derive(Clone)]
struct Drawing {
  compositor: Compositor,
  surface: CompositionDrawingSurface,
  alpha: CaptureAlpha,
  shown: Shown,
  /// Set once the first frame's mark is queued.
  is_marked: Arc<AtomicBool>,
}

/// Takes each frame arriving at a pool, on the pool's own thread, and
/// queues it to be drawn on the composition thread. Makes the pool anew
/// at the window's size when that changed, so later frames aren't cut.
fn frame_handler(
  dxgi: IDXGIDevice,
  size: SizeInt32,
  drawing: Drawing,
) -> TypedEventHandler<Direct3D11CaptureFramePool, IInspectable> {
  let pool_size = Mutex::new(size);

  TypedEventHandler::new(
    move |pool: &Option<Direct3D11CaptureFramePool>, _| {
      let Some(pool) = pool else {
        return Ok(());
      };
      // No new frame comes back as a null result, reported as an error
      // carrying `S_OK`.
      let frame = match pool.TryGetNextFrame() {
        Ok(frame) if !frame.as_raw().is_null() => frame,
        Ok(_) => return Ok(()),
        Err(err) if err.code().is_ok() => return Ok(()),
        Err(err) => return Err(err),
      };
      let content = frame.ContentSize()?;

      let drawing = drawing.clone();
      let posted = post_to_composition_thread(move || {
        match draw_frame(&drawing, &frame) {
          Ok(Some(drawn)) => {
            drawing
              .shown
              .size
              .store(pack_size(drawn), Ordering::Release);
            if !drawing.is_marked.swap(true, Ordering::AcqRel) {
              mark_after_commit(&drawing.compositor, &drawing.shown);
            }
          }
          Ok(None) => {}
          Err(err) => tracing::debug!("Captured frame not drawn: {err}"),
        }
      });
      if let Err(err) = posted {
        tracing::debug!("Captured frame not drawn: {err}");
      }

      let Ok(mut pool_size) = pool_size.lock() else {
        return Ok(());
      };
      let is_resized = content.Width != pool_size.Width
        || content.Height != pool_size.Height;
      if is_resized && content.Width > 0 && content.Height > 0 {
        pool.Recreate(
          &direct3d_of(&dxgi)?,
          PIXEL_FORMAT,
          POOL_FRAMES,
          content,
        )?;
        *pool_size = content;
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

/// Draws `frame` into the surface, resized to it. Returns the size
/// drawn, if one was.
fn draw_frame(
  drawing: &Drawing,
  frame: &Direct3D11CaptureFrame,
) -> windows::core::Result<Option<SizeInt32>> {
  let content = frame.ContentSize()?;
  let texture = frame.Surface()?;
  let held = texture.Description()?;
  // A window grown since the pool was made overflows its buffers: what
  // fits shows until a frame from the pool made anew.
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

  let surface = &drawing.surface;
  with_graphics_device(&drawing.compositor, |_| {
    let current = surface.SizeInt32()?;
    if current.Width != drawn.Width || current.Height != drawn.Height {
      surface.Resize(drawn)?;
    }
    draw_into(surface, &source, drawn, drawing.alpha)
  })?;
  Ok(Some(drawn))
}

/// Runs `f` on the capture thread and waits for its result.
fn run_on_capture_thread<T, F>(f: F) -> crate::Result<T>
where
  T: Send + 'static,
  F: FnOnce() -> windows::core::Result<T> + Send + 'static,
{
  let (tx, rx) = mpsc::channel();
  let sender = capture_thread().ok_or_else(|| {
    crate::Error::Platform("Capture thread unavailable.".to_string())
  })?;
  sender
    .send(Box::new(move || {
      let _ = tx.send(f());
    }))
    .map_err(|_| {
      crate::Error::Platform("Capture thread stopped.".to_string())
    })?;
  Ok(rx.recv_timeout(CAPTURE_THREAD_WAIT)??)
}

/// Queues `f` on the capture thread without waiting for it. Jobs run in
/// the order queued. Returns whether it was queued.
fn post_to_capture_thread(f: impl FnOnce() + Send + 'static) -> bool {
  capture_thread().is_some_and(|sender| sender.send(Box::new(f)).is_ok())
}

/// Longest a capture's start is waited for.
const CAPTURE_THREAD_WAIT: Duration = Duration::from_secs(5);

type CaptureJob = Box<dyn FnOnce() + Send>;

/// The capture thread's queue, starting the thread on first use: a
/// thread of the multithreaded apartment, where the capture classes live,
/// so calls on them never wait on another apartment.
fn capture_thread() -> Option<&'static mpsc::Sender<CaptureJob>> {
  static SENDER: OnceLock<Option<mpsc::Sender<CaptureJob>>> =
    OnceLock::new();

  SENDER
    .get_or_init(|| {
      let (tx, rx) = mpsc::channel::<CaptureJob>();
      let spawned = thread::Builder::new()
        .name("window-capture".to_string())
        .spawn(move || {
          // SAFETY: Called once, before any COM use on this thread.
          if let Err(err) =
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
          {
            tracing::warn!("Capture thread can't join the MTA: {err}");
            return;
          }
          for job in rx {
            job();
          }
        });
      match spawned {
        Ok(_) => Some(tx),
        Err(err) => {
          tracing::warn!("Failed to start the capture thread: {err}");
          None
        }
      }
    })
    .as_ref()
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
