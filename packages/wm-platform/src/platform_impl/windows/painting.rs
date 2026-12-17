//! Pictures the WM draws (e.g. text and panels), shown as composition
//! surface brushes.

use windows::{
  core::ComInterface,
  Graphics::{
    DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    SizeInt32,
  },
  Win32::{
    Foundation::POINT,
    Graphics::{
      Direct2D::{
        Common::{
          D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
          D2D_RECT_F, D2D_SIZE_U,
        },
        ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE,
        D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
      },
      Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    System::WinRT::Composition::ICompositionDrawingSurfaceInterop,
  },
  UI::Composition::{
    CompositionDrawingSurface, CompositionStretch, CompositionSurfaceBrush,
  },
};

use super::{
  composition::with_composition_thread,
  graphics_device::with_graphics_device,
};

/// A picture the WM draws, shown by any number of brushes.
pub(crate) struct Painting {
  surface: CompositionDrawingSurface,
  brush: CompositionSurfaceBrush,
  size: (i32, i32),
}

impl Painting {
  /// An empty painting, a pixel large until drawn.
  pub(crate) fn create() -> crate::Result<Self> {
    let (surface, brush) = with_composition_thread(|compositor, _| {
      with_graphics_device(&compositor, |device| {
        let surface = device.composition.CreateDrawingSurface2(
          SizeInt32 {
            Width: 1,
            Height: 1,
          },
          DirectXPixelFormat::B8G8R8A8UIntNormalized,
          DirectXAlphaMode::Premultiplied,
        )?;
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok((surface, brush))
      })
    })?;

    Ok(Self {
      surface,
      brush,
      size: (1, 1),
    })
  }

  /// Size in pixels of what was drawn last.
  pub(crate) fn size(&self) -> (i32, i32) {
    self.size
  }

  /// A brush showing what was drawn, stretched over what it fills.
  pub(crate) fn brush(&self) -> &CompositionSurfaceBrush {
    &self.brush
  }

  /// Draws `pixels`, `width` by `height` premultiplied BGRA rows top-down,
  /// over the whole painting, which takes their size. Waits until drawn,
  /// so a brush shown next shows it.
  pub(crate) fn draw(
    &mut self,
    width: i32,
    height: i32,
    pixels: Vec<u32>,
  ) -> crate::Result<()> {
    if width <= 0 || height <= 0 {
      return Ok(());
    }
    let surface = self.surface.clone();
    with_composition_thread(move |compositor, _| {
      with_graphics_device(&compositor, |_| {
        draw_pixels(&surface, width, height, &pixels)
      })
    })?;
    self.size = (width, height);
    Ok(())
  }
}

/// Resizes `surface` to `width` by `height` and draws `pixels` over it.
#[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
fn draw_pixels(
  surface: &CompositionDrawingSurface,
  width: i32,
  height: i32,
  pixels: &[u32],
) -> windows::core::Result<()> {
  let size = SizeInt32 {
    Width: width,
    Height: height,
  };
  let current = surface.SizeInt32()?;
  if current.Width != width || current.Height != height {
    surface.Resize(size)?;
  }

  let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
  let mut origin = POINT::default();
  // SAFETY: `interop` wraps a live surface; `origin` outlives the call,
  // and the requested interface is the one `BeginDraw` documents.
  let context: ID2D1DeviceContext =
    unsafe { interop.BeginDraw(None, &raw mut origin) }?;

  let properties = D2D1_BITMAP_PROPERTIES1 {
    pixelFormat: D2D1_PIXEL_FORMAT {
      format: DXGI_FORMAT_B8G8R8A8_UNORM,
      alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
    },
    dpiX: 96.0,
    dpiY: 96.0,
    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
    colorContext: std::mem::ManuallyDrop::new(None),
  };
  let (left, top) = (origin.x as f32, origin.y as f32);
  let destination = D2D_RECT_F {
    left,
    top,
    right: left + width as f32,
    bottom: top + height as f32,
  };

  // SAFETY: `context` is the live context `BeginDraw` returned, drawing
  // only into this surface's part of its atlas. `pixels` holds `width` by
  // `height` pixels, a row `width * 4` bytes, and outlives the copy into
  // the bitmap. Pinned to 96 DPI, a DIP is a pixel.
  let drawn = unsafe {
    context.SetDpi(96.0, 96.0);
    context.Clear(Some(&TRANSPARENT));
    context
      .CreateBitmap2(
        D2D_SIZE_U {
          width: width as u32,
          height: height as u32,
        },
        Some(pixels.as_ptr().cast()),
        width as u32 * 4,
        &raw const properties,
      )
      .map(|bitmap| {
        context.DrawBitmap2(
          &bitmap,
          Some(&raw const destination),
          1.0,
          D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
          None,
          None,
        );
      })
  };

  // SAFETY: Paired with the `BeginDraw` above, and must run even when the
  // draw failed: an open surface would wedge every later draw.
  let ended = unsafe { interop.EndDraw() };
  ended.and(drawn)
}

const TRANSPARENT: D2D1_COLOR_F = D2D1_COLOR_F {
  r: 0.0,
  g: 0.0,
  b: 0.0,
  a: 0.0,
};
