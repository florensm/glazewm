//! The overview's thumbnails as composition visuals (see
//! `overview::thumbnail`): pictures the WM draws, and live captures of
//! windows, on a topmost visual tree of each overview screen's window,
//! over the backdrop's own tree.

use std::{
  cell::Cell,
  time::{Duration, Instant},
};

use windows::{
  core::{h, ComInterface},
  Foundation::Numerics::{Vector2, Vector3},
  Graphics::{
    DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    SizeInt32,
  },
  Win32::{
    Foundation::{HWND, POINT},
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
    System::WinRT::Composition::{
      ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop,
    },
  },
  UI::Composition::{
    CompositionDrawingSurface, CompositionRoundedRectangleGeometry,
    CompositionStretch, CompositionSurfaceBrush, ContainerVisual,
    Desktop::DesktopWindowTarget, SpriteVisual,
  },
};

use super::{
  composition::with_composition_thread,
  graphics_device::with_graphics_device,
  turned_visual::to_matrix4x4,
  window_capture::{CaptureAlpha, WindowCapture},
};

/// The topmost visual tree of an overview screen's window, which its
/// thumbnails are stacked in, the last added on top.
pub(crate) struct VisualHost {
  /// Binds `root` to the window. Kept alive but never touched again:
  /// dropping it would unbind composition from the window.
  _target: DesktopWindowTarget,
  root: ContainerVisual,
}

impl VisualHost {
  /// Roots a tree on `hwnd`, which must have been created with
  /// `WS_EX_NOREDIRECTIONBITMAP`. Topmost, so it shows over the
  /// backdrop's tree on the same window.
  pub(crate) fn create(hwnd: HWND) -> crate::Result<Self> {
    let hwnd = hwnd.0;
    let (target, root) = with_composition_thread(move |compositor, _| {
      // SAFETY: `hwnd` is a valid, already-created top-level window.
      let target = unsafe {
        compositor
          .cast::<ICompositorDesktopInterop>()?
          .CreateDesktopWindowTarget(HWND(hwnd), true)?
      };
      let root = compositor.CreateContainerVisual()?;
      target.SetRoot(&root)?;
      Ok((target, root))
    })?;

    Ok(Self {
      _target: target,
      root,
    })
  }
}

/// A picture the WM draws, shown by any number of thumbnails.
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
  /// so a thumbnail shown next shows it.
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

/// A window captured live, shown by any number of thumbnails.
pub(crate) struct WindowFeed {
  capture: WindowCapture,
  brush: CompositionSurfaceBrush,
}

impl WindowFeed {
  /// Starts capturing `source`. Fails for a window that can't be
  /// captured, e.g. a minimized one.
  pub(crate) fn start(
    source: HWND,
    alpha: CaptureAlpha,
  ) -> crate::Result<Self> {
    let capture = WindowCapture::start(source, alpha)?;
    let surface = capture.surface().clone();
    let brush = with_composition_thread(move |compositor, _| {
      let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
      brush.SetStretch(CompositionStretch::Fill)?;
      Ok(brush)
    })?;

    Ok(Self { capture, brush })
  }

  /// Size in pixels of the frame it shows.
  pub(crate) fn size(&self) -> (i32, i32) {
    self.capture.size()
  }

  pub(crate) fn has_frame(&self) -> bool {
    self.capture.has_frame()
  }

  /// Shows it without fading in, once its first frame came.
  pub(crate) fn show_ready(&self) -> crate::Result<()> {
    self.capture.show_ready()
  }
}

/// What a thumbnail's visual shows, and how it fades in.
pub(crate) enum Content<'a> {
  Painting(&'a Painting),
  /// Faded in as its first frame comes.
  Feed(&'a WindowFeed),
}

/// Where a thumbnail's visual shows, in its screen's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VisualPlacement {
  /// What shows of it: content outside is cut off.
  pub shown: [f32; 4],
  /// Where the whole content lands, from `shown`'s top-left.
  pub content: [f32; 4],
  /// Corners of `shown` are rounded off this far.
  pub corner: f32,
  pub opacity: f32,
  /// Puts `shown`'s top-left corner, at the origin, where it shows on
  /// screen, e.g. a translation to `shown`'s position, turned in 3D.
  pub matrix: [[f32; 4]; 4],
}

/// A thumbnail's visual: `outer`, cut to what shows, holding `content`.
pub(crate) struct ThumbnailVisual {
  root: ContainerVisual,
  outer: ContainerVisual,
  content: SpriteVisual,
  geometry: CompositionRoundedRectangleGeometry,
  is_visible: bool,
}

impl ThumbnailVisual {
  /// Adds a hidden visual showing `content` on top of `host`'s tree.
  pub(crate) fn create(
    host: &VisualHost,
    content: &Content,
  ) -> crate::Result<Self> {
    let root = host.root.clone();
    let (brush, ready) = match content {
      Content::Painting(painting) => (painting.brush.clone(), None),
      Content::Feed(feed) => {
        (feed.brush.clone(), Some(feed.capture.ready().clone()))
      }
    };

    let (outer, sprite, geometry) =
      with_composition_thread(move |compositor, _| {
        let outer = compositor.CreateContainerVisual()?;
        let geometry = compositor.CreateRoundedRectangleGeometry()?;
        outer.SetClip(
          &compositor.CreateGeometricClipWithGeometry(&geometry)?,
        )?;
        outer.SetIsVisible(false)?;

        let sprite = compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        if let Some(ready) = ready {
          let fade = compositor
            .CreateExpressionAnimationWithExpression(h!("feed.Ready"))?;
          fade.SetReferenceParameter(h!("feed"), &ready)?;
          sprite.StartAnimation(h!("Opacity"), &fade)?;
        }
        outer.Children()?.InsertAtTop(&sprite)?;
        Ok((outer, sprite, geometry))
      })?;
    root.Children()?.InsertAtTop(&outer)?;

    Ok(Self {
      root,
      outer,
      content: sprite,
      geometry,
      is_visible: false,
    })
  }

  /// Shows it as `placement` says.
  pub(crate) fn show(
    &mut self,
    placement: &VisualPlacement,
  ) -> crate::Result<()> {
    let started = Instant::now();
    let shown = self.set_placement(placement);
    SHOW_COST.with(|cost| {
      let (count, took) = cost.get();
      cost.set((count + 1, took + started.elapsed()));
    });
    shown
  }

  fn set_placement(
    &mut self,
    placement: &VisualPlacement,
  ) -> crate::Result<()> {
    let [_, _, w, h] = placement.shown;
    let [cx, cy, cw, ch] = placement.content;
    // Placed by the matrix alone, so it turns about the point it says
    // whatever order composition applies `Offset` in.
    self.outer.SetSize(Vector2 { X: w, Y: h })?;
    self
      .outer
      .SetTransformMatrix(to_matrix4x4(&placement.matrix))?;
    self.outer.SetOpacity(placement.opacity)?;
    self.geometry.SetSize(Vector2 { X: w, Y: h })?;
    self.geometry.SetCornerRadius(Vector2 {
      X: placement.corner,
      Y: placement.corner,
    })?;
    self.content.SetOffset(Vector3 {
      X: cx,
      Y: cy,
      Z: 0.0,
    })?;
    self.content.SetSize(Vector2 { X: cw, Y: ch })?;
    if !self.is_visible {
      self.outer.SetIsVisible(true)?;
      self.is_visible = true;
    }
    Ok(())
  }

  pub(crate) fn hide(&mut self) -> crate::Result<()> {
    if self.is_visible {
      self.outer.SetIsVisible(false)?;
      self.is_visible = false;
    }
    Ok(())
  }
}

thread_local! {
  /// Visuals placed on this thread, and the time it took, since the last
  /// `take_show_cost`.
  static SHOW_COST: Cell<(u32, Duration)> = const { Cell::new((0, Duration::ZERO)) };
}

/// Visuals placed on this thread since the last call, and how long their
/// property changes took: a frame's share of composition calls.
pub(crate) fn take_show_cost() -> (u32, Duration) {
  SHOW_COST.with(|cost| cost.replace((0, Duration::ZERO)))
}

impl Drop for ThumbnailVisual {
  fn drop(&mut self) {
    if let Ok(children) = self.root.Children() {
      let _ = children.Remove(&self.outer);
    }
  }
}
