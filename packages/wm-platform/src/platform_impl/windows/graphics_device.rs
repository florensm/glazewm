//! The Direct3D/Direct2D device stack backing the wallpaper backdrop and
//! the captures turned windows are drawn from (see `window_capture`).
//!
//! `Windows.UI.Composition` can only hand out a drawable surface through a
//! `CompositionGraphicsDevice`, and that in turn only wraps a real D2D
//! device -- so the wallpaper backdrop needs a rendering stack of its own:
//! D3D11 -> DXGI -> D2D1, plus a WIC factory to decode the wallpaper file.
//!
//! # Threading
//!
//! Composition objects are agile, but the D2D and WIC interfaces here are
//! not, and neither is `ID3D11Device`. Everything in this module therefore
//! lives in thread-local storage on the composition thread (see
//! `composition`'s module docs) and is only reachable from a closure
//! running there.

use std::cell::RefCell;

use windows::{
  core::ComInterface,
  Foundation::TypedEventHandler,
  Graphics::DirectX::Direct3D11::IDirect3DDevice,
  Win32::{
    Foundation::E_FAIL,
    Graphics::{
      Direct2D::{D2D1CreateDevice, ID2D1Device},
      Direct3D::{
        D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
      },
      Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
      },
      Dxgi::{IDXGIDevice, DXGI_ADAPTER_DESC},
      Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
    },
    System::{
      Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
      WinRT::{
        Composition::ICompositorInterop,
        Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
      },
    },
  },
  UI::Composition::{CompositionGraphicsDevice, Compositor},
};

/// The rendering stack a baked wallpaper surface is drawn with.
pub(crate) struct GraphicsDevice {
  /// Root of the stack: `_d2d` and `composition` are built on it and
  /// would be invalidated by its loss. Captured frames are made on it
  /// too, so they draw into its surfaces without a copy across devices.
  d3d: ID3D11Device,

  /// Held for the same reason as `d3d`: `composition` wraps it, and
  /// drawing goes through the device context `BeginDraw` hands back
  /// rather than one created here.
  _d2d: ID2D1Device,

  /// Allocates the composition surfaces the baked wallpaper is drawn
  /// into.
  pub(crate) composition: CompositionGraphicsDevice,

  /// Decodes the wallpaper image file.
  pub(crate) imaging: IWICImagingFactory,
}

impl GraphicsDevice {
  /// The device's DXGI side, which, unlike its `WinRT` one (see
  /// [`direct3d_of`]), can go to another thread.
  pub(crate) fn dxgi(&self) -> windows::core::Result<IDXGIDevice> {
    self.d3d.cast()
  }

  fn create(compositor: &Compositor) -> windows::core::Result<Self> {
    let d3d = create_d3d_device()?;
    // Free-threaded capture frame pools copy frames in on their own
    // threads, with this device's context, while this thread draws.
    // SAFETY: Every D3D11 device of Windows 10 or later implements
    // `ID3D11Multithread`.
    unsafe {
      d3d
        .cast::<ID3D11Multithread>()?
        .SetMultithreadProtected(true);
    }

    // SAFETY: Every D3D11 device implements `IDXGIDevice`.
    let dxgi: IDXGIDevice = d3d.cast()?;

    if let Err(err) = log_adapter(&dxgi) {
      tracing::debug!(
        "Couldn't tell the backdrop device's adapter: {err}."
      );
    }

    // SAFETY: `dxgi` is a live device; passing no creation properties
    // takes D2D's defaults (single-threaded, matching this module's
    // thread-local ownership, and no debug layer).
    let d2d = unsafe { D2D1CreateDevice(&dxgi, None)? };

    // SAFETY: `compositor` is live, and `CreateGraphicsDevice` accepts an
    // `ID2D1Device` as its rendering device.
    let composition = unsafe {
      compositor
        .cast::<ICompositorInterop>()?
        .CreateGraphicsDevice(&d2d)?
    };

    // SAFETY: `CLSID_WICImagingFactory` is a valid in-process CLSID and
    // the inferred interface is the one it implements.
    let imaging = unsafe {
      CoCreateInstance(
        &CLSID_WICImagingFactory,
        None,
        CLSCTX_INPROC_SERVER,
      )?
    };

    Ok(Self {
      d3d,
      _d2d: d2d,
      composition,
      imaging,
    })
  }
}

/// The `WinRT` Direct3D device of `dxgi`, e.g. for a capture frame pool.
pub(crate) fn direct3d_of(
  dxgi: &IDXGIDevice,
) -> windows::core::Result<IDirect3DDevice> {
  // SAFETY: `dxgi` is the DXGI side of a live device.
  unsafe { CreateDirect3D11DeviceFromDXGIDevice(dxgi)? }.cast()
}

/// Creates a BGRA-capable D3D11 device, preferring the GPU and falling
/// back to the software rasterizer.
///
/// `D3D11_CREATE_DEVICE_BGRA_SUPPORT` is mandatory, not an optimization:
/// D2D interop refuses a device created without it. The WARP fallback
/// covers machines with no usable D3D11 driver at all (some VMs, some RDP
/// sessions) -- a baked wallpaper is drawn once and then only read by the
/// compositor, so software rasterization there costs nothing per frame.
fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
  fn create(
    driver: D3D_DRIVER_TYPE,
  ) -> windows::core::Result<ID3D11Device> {
    let mut device = None;

    // SAFETY: All out-parameters are optional and `device` outlives the
    // call; passing no adapter is required when a driver type is given.
    unsafe {
      D3D11CreateDevice(
        None,
        driver,
        None,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&raw mut device),
        None,
        None,
      )?;
    }

    device.ok_or_else(|| windows::core::Error::from(E_FAIL))
  }

  create(D3D_DRIVER_TYPE_HARDWARE).or_else(|err| {
    tracing::debug!("No hardware D3D11 device for the wallpaper backdrop, falling back to WARP: {err}.");
    create(D3D_DRIVER_TYPE_WARP)
  })
}

/// Logs which adapter `device` was created on, as a warning when another
/// adapter drives a display: the device is created with no adapter, so
/// which one it gets is up to Windows (and its per-app graphics
/// preference). Backdrops drawn on one adapter and shown on another are
/// copied across, and a device on a discrete GPU keeps it powered.
fn log_adapter(device: &IDXGIDevice) -> crate::Result<()> {
  let mut desc = DXGI_ADAPTER_DESC::default();

  // SAFETY: `device` is live, and `desc` a stack-allocated out-parameter.
  unsafe { device.GetAdapter()?.GetDesc(&raw mut desc)? };
  let luid = (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);

  let adapters = crate::display_adapters()?;
  let name = adapters
    .iter()
    .find(|adapter| adapter.luid == luid)
    .map_or("an unlisted adapter", |adapter| adapter.name.as_str());

  let others = adapters
    .iter()
    .filter(|adapter| adapter.luid != luid && !adapter.displays.is_empty())
    .map(|adapter| {
      format!("{} on \"{}\"", adapter.displays.join(", "), adapter.name)
    })
    .collect::<Vec<_>>();

  if others.is_empty() {
    tracing::info!("Backdrops are drawn on \"{name}\".");
  } else {
    tracing::warn!(
      "Backdrops are drawn on \"{name}\", but another adapter drives {}.",
      others.join("; ")
    );
  }

  Ok(())
}

thread_local! {
  /// The composition thread's graphics device, built on first use.
  ///
  /// `RefCell` rather than `OnceCell` because [`reset`] has to be able to
  /// tear a lost device down and let the next bake build a fresh one.
  static GRAPHICS_DEVICE: RefCell<Option<GraphicsDevice>> =
    const { RefCell::new(None) };
}

/// Runs `f` against the composition thread's graphics device, creating it
/// on first use.
///
/// A device is subscribed to its own `RenderingDeviceReplaced` as it is
/// created: the surfaces drawn through it survive a device swap (brushes
/// keep pointing at them) but their contents don't, so without a redraw
/// every backdrop would go blank after a driver update or a TDR
/// until something forced a new one.
///
/// Fails rather than panics when the device is already borrowed further up
/// the stack: a `RenderingDeviceReplaced` callback can land on this thread
/// while a bake is in flight, and losing that one redraw is preferable to
/// taking the process down.
pub(crate) fn with_graphics_device<T>(
  compositor: &Compositor,
  f: impl FnOnce(&GraphicsDevice) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
  GRAPHICS_DEVICE.with(|cell| {
    let mut slot = cell.try_borrow_mut().map_err(|_| {
      windows::core::Error::new(
        E_FAIL,
        "Graphics device is already in use on this thread.".into(),
      )
    })?;

    if slot.is_none() {
      let device = GraphicsDevice::create(compositor)?;
      let redraw_compositor = compositor.clone();
      device.composition.RenderingDeviceReplaced(
        &TypedEventHandler::new(move |_, _| {
          super::wallpaper_surface::redraw_cached(&redraw_compositor);
          Ok(())
        }),
      )?;
      *slot = Some(device);
    }

    let device = slot.as_ref().expect("populated above");
    f(device)
  })
}

/// Drops the cached device so the next [`with_graphics_device`] call
/// builds a fresh one.
///
/// Called after a draw fails, which on this stack almost always means the
/// GPU device was removed or reset (driver update, TDR, adapter change);
/// every interface above is invalidated together in that case, so the
/// whole stack goes rather than any single one being repaired.
pub(crate) fn reset() {
  GRAPHICS_DEVICE.with(|cell| {
    if let Ok(mut slot) = cell.try_borrow_mut() {
      slot.take();
    }
  });
}
