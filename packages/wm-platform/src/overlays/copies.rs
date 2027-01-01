//! Copies of what is drawn with a window, its border ring and backdrop,
//! carried by a surrogate that stands in for the window while it moves (a
//! `WorkspaceSurrogate` or a `WindowPeek`).
//!
//! Each is a thumbnail of a window of its own, resting where the window
//! does (a ring parked by `NativeBorderOverlay::park`), so it moves in the
//! same DWM thumbnail updates as the
//! window's copy rather than through its own window or visual tree, which
//! reach DWM on schedules of their own. The backdrop is cut from one that
//! spans the monitor instead (see `BackdropSource`).

use std::{rc::Rc, sync::Arc};

use windows::Win32::Foundation::{HWND, RECT};

use crate::{
  backdrop_source::{BackdropSource, FillSource, VignetteSource},
  corner_bands::{band_count, band_rects},
  dwm_thumbnail::{clip_rects, Look, Thumbnail},
  lerp_f32,
  native_surrogate::{fill_start, placed_rects},
  parallax_crop_origin, BackdropOverlayParams, EdgeColors, Rect,
  StyleBlend, TabBarPlace,
};

/// Where a surrogate draws its window: at `frame`, cut at `clip`, into a
/// surrogate whose top-left is at `origin`.
#[derive(Clone)]
struct Placement {
  frame: Rect,
  clip: Rect,
  origin: (i32, i32),
  /// The window's visible frame as drawn, when it is not `frame` scaled
  /// from where the window rested: one drawn 1:1 keeps its invisible
  /// borders' width, which scaling would not.
  visible_frame: Option<Rect>,
}

/// How a copy of a window's backdrop is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cut {
  /// One rectangle: square corners.
  Whole,
  /// `2 * n + 1` rows following its rounded corners (see `corner_bands`).
  Rows(usize),
}

impl Cut {
  /// How a copy of `params`' backdrop is cut under a ring `ring_width`
  /// wide.
  fn of(params: &BackdropOverlayParams, ring_width: Option<f32>) -> Self {
    if params.corner_radius > 0.0 {
      Self::Rows(band_count(params.corner_radius, ring_width))
    } else {
      Self::Whole
    }
  }

  /// Thumbnails it is drawn with.
  fn thumbnails(self) -> usize {
    match self {
      Self::Whole => 1,
      Self::Rows(bands) => 2 * bands + 1,
    }
  }

  /// The parts of a window's frame at `frame` it draws, one per
  /// thumbnail, for corners `radius` round at rest, scaled by `scale`.
  fn rows(
    self,
    frame: &Rect,
    radius: f32,
    scale: (f32, f32),
  ) -> Vec<Option<Rect>> {
    match self {
      Self::Whole => vec![Some(frame.clone())],
      Self::Rows(bands) => {
        band_rects(frame, (radius * scale.0, radius * scale.1), bands)
      }
    }
  }
}

/// A thumbnail of a window drawn around another one, whole or in rows.
struct OverlayCopy {
  /// One per row of `cut`.
  thumbnails: Vec<Thumbnail>,
  cut: Cut,
  /// Where the window the thumbnail is of is.
  rest: Rect,
  /// Where the window it is drawn around was when `source` was put at
  /// `rest`, which it keeps to that window as it moves.
  window_rest: Rect,
}

impl OverlayCopy {
  /// Draws the copy around its window as `placement` places it, stretched
  /// over the window's visible frame when that is drawn as it is, in
  /// `rows` (see [`Cut::rows`]).
  fn place(&mut self, placement: &Placement, rows: &[Option<Rect>]) {
    let Placement {
      frame,
      clip,
      origin,
      visible_frame,
    } = placement;

    let whole = match visible_frame {
      Some(visible_frame) => {
        copy_rects(&self.rest, &self.rest, visible_frame, clip, *origin)
      }
      None => {
        copy_rects(&self.rest, &self.window_rest, frame, clip, *origin)
      }
    };
    let Some((rc_src, rc_dst)) = whole else {
      for thumbnail in &mut self.thumbnails {
        thumbnail.hide();
      }
      return;
    };

    if self.cut == Cut::Whole {
      if let Some(thumbnail) = self.thumbnails.first_mut() {
        let _ = thumbnail.show(rc_src, rc_dst);
      }
      return;
    }

    for (thumbnail, row) in self.thumbnails.iter_mut().zip(rows) {
      match row
        .as_ref()
        .and_then(|row| clip_rects(rc_src, rc_dst, &shifted(row, *origin)))
      {
        Some((rc_src, rc_dst)) => {
          let _ = thumbnail.show(rc_src, rc_dst);
        }
        None => thumbnail.hide(),
      }
    }
  }
}

/// A copy of a stack's tab bar beside its window, drawn 1:1 from the bar's
/// window, which is painted at the bar's size wherever the window is (see
/// `NativeStackTabBar::set_cloaked`), so its tabs are never stretched.
struct BarCopy {
  thumbnail: Thumbnail,
  source: isize,
  place: TabBarPlace,
  opacity: u8,
}

impl BarCopy {
  fn place(&mut self, placement: &Placement) {
    let outer = self.place.rect(&placement.frame);
    match bar_rects(&outer, &placement.clip, placement.origin) {
      Some((source, dest)) => {
        let _ = self.thumbnail.set(Look {
          source: Some(source),
          dest,
          opacity: self.opacity,
          visible: true,
        });
      }
      None => self.thumbnail.hide(),
    }
  }
}

/// `(rcSource, rcDestination)` drawing a tab bar at `outer`, cut at `clip`
/// as its window is, into a surrogate whose top-left is at `origin`: the
/// bar's window holds only the part inside `clip`, from its own top-left.
/// `None` when none of it is inside.
fn bar_rects(
  outer: &Rect,
  clip: &Rect,
  origin: (i32, i32),
) -> Option<(RECT, RECT)> {
  let visible = outer.intersection(clip)?;

  Some((
    RECT {
      left: 0,
      top: 0,
      right: visible.width(),
      bottom: visible.height(),
    },
    RECT {
      left: visible.left - origin.0,
      top: visible.top - origin.1,
      right: visible.right - origin.0,
      bottom: visible.bottom - origin.1,
    },
  ))
}

/// One of the thumbnails a [`RingCopy`] is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RingPart {
  /// The whole ring, stretched along with its window.
  Whole,
  /// One cell of the ring cut three by three, by column and row: its
  /// corners drawn 1:1, its edges stretched along their length only. The
  /// middle cell, inside the ring, is never drawn.
  Cell(Band, Band),
}

/// Which third of a ring cut three by three, along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Band {
  Start,
  Middle,
  End,
}

impl RingPart {
  /// The parts a ring is drawn with: whole, or with `corner_reach`, in the
  /// eight cells around its middle.
  fn all(corner_reach: Option<i32>) -> Vec<Self> {
    const BANDS: [Band; 3] = [Band::Start, Band::Middle, Band::End];

    if corner_reach.is_none() {
      return vec![Self::Whole];
    }

    BANDS
      .iter()
      .flat_map(|&row| BANDS.iter().map(move |&column| (column, row)))
      .filter(|&cell| cell != (Band::Middle, Band::Middle))
      .map(|(column, row)| Self::Cell(column, row))
      .collect()
  }
}

/// A copy of a window's border ring: whole, scaled with its window, or in
/// cells, so a window resized on its copy keeps its ring's width and
/// corners (see [`ring_part_rects`]).
struct RingCopy {
  /// One thumbnail of `source` per part, in the order registered.
  parts: Vec<(RingPart, Thumbnail)>,
  source: isize,
  /// Where `source` is.
  rest: Rect,
  /// Where the window it is drawn around was when `source` was put at
  /// `rest`, which it keeps to that window as it moves.
  window_rest: Rect,
  /// How far in from its outer edge its corners reach, when drawn in
  /// cells.
  corner_reach: Option<i32>,
}

impl RingCopy {
  /// Draws the ring around its window as `placement` places it.
  fn place(&mut self, placement: &Placement) {
    let Placement {
      frame,
      clip,
      origin,
      ..
    } = placement;

    for (part, thumbnail) in &mut self.parts {
      match ring_part_rects(
        *part,
        &self.rest,
        &self.window_rest,
        frame,
        clip,
        *origin,
        self.corner_reach.unwrap_or_default(),
      ) {
        Some((rc_src, rc_dst)) => {
          let _ = thumbnail.show(rc_src, rc_dst);
        }
        None => thumbnail.hide(),
      }
    }
  }

  /// Registers the ring's parts on `dest` anew, cut by `corner_reach`, so
  /// they stack above thumbnails registered there since: as they were,
  /// or, cut anew, drawn as `placement` places them, at the opacity they
  /// were drawn at. All go up before the old ones go, so no composition
  /// shows neither; if any fails, the old ones stay. Returns whether the
  /// new ones went up. `held` ones are kept hidden (see
  /// `Thumbnail::set_held`).
  fn register_anew(
    &mut self,
    dest: HWND,
    corner_reach: Option<i32>,
    placement: Option<&Placement>,
    held: bool,
  ) -> bool {
    let parts = if corner_reach == self.corner_reach {
      self
        .parts
        .iter()
        .map(|(part, thumbnail)| (*part, *thumbnail.look()))
        .collect::<Vec<_>>()
    } else {
      let opacity = self
        .parts
        .first()
        .map_or(0, |(_, thumbnail)| thumbnail.look().opacity);
      let is_shown = self
        .parts
        .iter()
        .any(|(_, thumbnail)| thumbnail.look().visible);
      self.looks(corner_reach, placement.filter(|_| is_shown), opacity)
    };

    let Some(parts) = register_all(dest, HWND(self.source), parts, held)
    else {
      return false;
    };
    self.parts = parts;
    self.corner_reach = corner_reach;
    true
  }

  /// Each part of the ring cut by `corner_reach`, with how it is drawn at
  /// `opacity` as `placement` places it, or hidden without one.
  fn looks(
    &self,
    corner_reach: Option<i32>,
    placement: Option<&Placement>,
    opacity: u8,
  ) -> Vec<(RingPart, Look)> {
    RingPart::all(corner_reach)
      .into_iter()
      .map(|part| {
        let rects = placement.and_then(|placement| {
          ring_part_rects(
            part,
            &self.rest,
            &self.window_rest,
            &placement.frame,
            &placement.clip,
            placement.origin,
            corner_reach.unwrap_or_default(),
          )
        });
        let look = rects.map_or(
          Look {
            opacity,
            ..Look::default()
          },
          |(source, dest)| Look {
            source: Some(source),
            dest,
            opacity,
            visible: true,
          },
        );
        (part, look)
      })
      .collect()
  }

  fn set_opacity(&mut self, opacity: u8) {
    for (_, thumbnail) in &mut self.parts {
      let _ = thumbnail.set_opacity(opacity);
    }
  }

  fn hide(&mut self) {
    for (_, thumbnail) in &mut self.parts {
      thumbnail.hide();
    }
  }

  fn set_held(&mut self, held: bool) {
    for (_, thumbnail) in &mut self.parts {
      thumbnail.set_held(held);
    }
  }

  fn part_kinds(&self) -> Vec<RingPart> {
    self.parts.iter().map(|(part, _)| *part).collect()
  }
}

/// Whether a ring copy of the overlay `kept_source`, drawn with
/// `kept_parts`, can draw the ring of `source` cut by `corner_reach`: the
/// same overlay window, cut into the same parts. Its rects and looks are
/// set anew whatever its width or style, as a thumbnail draws its source
/// as that is now.
fn keeps_ring(
  kept_source: isize,
  source: isize,
  kept_parts: &[RingPart],
  corner_reach: Option<i32>,
) -> bool {
  kept_source == source && kept_parts == RingPart::all(corner_reach)
}

/// Registers a thumbnail of `source` on `dest` drawing each of `parts` as
/// its look says from its first frame, or none if any fails. `held` ones
/// are kept hidden (see `Thumbnail::set_held`).
fn register_all(
  dest: HWND,
  source: HWND,
  parts: Vec<(RingPart, Look)>,
  held: bool,
) -> Option<Vec<(RingPart, Thumbnail)>> {
  parts
    .into_iter()
    .map(|(part, look)| {
      Thumbnail::register_held(dest, source, look, held)
        .map(|thumbnail| (part, thumbnail))
    })
    .collect()
}

/// The two strips in a window's edge colors that cover the part of its
/// frame its content does not reach (see [`fill_strips`]).
struct FillCopy {
  /// Declared before `source`, so they are unregistered before that
  /// window goes.
  right: Thumbnail,
  bottom: Thumbnail,
  source: Rc<FillSource>,
  /// Whether it is drawn, and at what opacities, right of the content and
  /// under it, when it is.
  is_shown: bool,
  opacity: (u8, u8),
}

impl FillCopy {
  /// Draws the strips around content covering `covered` of a frame at
  /// `frame`, cut at `clip`, into a surrogate whose top-left is at
  /// `origin`, at `opacity` each.
  fn place(
    &mut self,
    frame: &Rect,
    covered: (i32, i32),
    opacity: (u8, u8),
    clip: &Rect,
    origin: (i32, i32),
  ) {
    let is_even = opacity.0 == opacity.1;
    let strips = fill_strips(frame, covered, is_even, clip, origin);
    self.opacity = opacity;
    self.apply_opacity();

    // To the clip's size at once, rather than growing with the frame.
    if let Err(err) = self.source.reach((
      frame.width().max(clip.width()),
      frame.height().max(clip.height()),
    )) {
      tracing::warn!("Failed to size a window's fill: {err}");
    }

    // Along the edge 1:1, where the colors were sampled, and stretched
    // across it.
    let [right, bottom] = strips;
    let (left, top) = (frame.x() - origin.0, frame.y() - origin.1);
    show_or_hide(&mut self.right, right, |dest| {
      self.source.right_part(dest.top - top, dest.bottom - top)
    });
    show_or_hide(&mut self.bottom, bottom, |dest| {
      self.source.bottom_part(dest.left - left, dest.right - left)
    });
  }

  /// Applies whether it is shown and its opacity to its thumbnails.
  fn apply_opacity(&mut self) {
    let (right, bottom) =
      if self.is_shown { self.opacity } else { (0, 0) };
    let _ = self.right.set_opacity(right);
    let _ = self.bottom.set_opacity(bottom);
  }

  fn set_held(&mut self, held: bool) {
    self.right.set_held(held);
    self.bottom.set_held(held);
  }

  /// Draws nothing, as one just registered: hidden, not shown, at no
  /// opacity.
  fn reset(&mut self) {
    self.is_shown = false;
    self.opacity = (0, 0);
    self.apply_opacity();
    self.right.hide();
    self.bottom.hide();
  }
}

/// A copy of the window itself over its content and its fill, to be frozen
/// as it is before its size changes (see `Thumbnail::freeze`).
struct StillCopy {
  thumbnail: Thumbnail,
  source: isize,
  /// Registered anew once it is, it would show the window as it is by
  /// then.
  is_frozen: bool,
}

/// Shows on `thumbnail`, at `dest`, the part of its source `source_of`
/// gives for it, or nothing without one.
fn show_or_hide(
  thumbnail: &mut Thumbnail,
  dest: Option<RECT>,
  source_of: impl FnOnce(RECT) -> RECT,
) {
  match dest {
    Some(dest) => {
      let _ = thumbnail.show(source_of(dest), dest);
    }
    None => thumbnail.hide(),
  }
}

/// The part behind a window of a backdrop spanning its monitor, in one
/// style.
struct CropCopy {
  /// One per row of `cut`. Declared before `source`, so they are
  /// unregistered before that window goes.
  thumbnails: Vec<Thumbnail>,
  source: Rc<BackdropSource>,
  params: BackdropOverlayParams,
  cut: Cut,
}

impl CropCopy {
  /// Draws the crop for a window with its frame at `window_frame`, its
  /// corners scaled by `scale` from where it rested, cut and placed as
  /// `placement` says.
  fn place(
    &mut self,
    window_frame: &Rect,
    scale: (f32, f32),
    placement: &Placement,
  ) {
    let monitor = self.source.monitor();
    let rows =
      self
        .cut
        .rows(window_frame, self.params.corner_radius, scale);

    for (thumbnail, row) in self.thumbnails.iter_mut().zip(rows) {
      match row
        .and_then(|row| row.intersection(&placement.clip))
        .and_then(|shown| {
          crop_rects(
            &shown,
            window_frame,
            monitor,
            self.params.parallax,
            placement.origin,
          )
        }) {
        Some((rc_src, rc_dst)) => {
          let _ = thumbnail.show(rc_src, rc_dst);
        }
        None => thumbnail.hide(),
      }
    }
  }
}

/// `(rcSource, rcDestination)` drawing the part `shown` of the backdrop of
/// a window at `frame`, from a source spanning `monitor` whose image the
/// backdrop is cut from (see `parallax_crop_origin`), into a surrogate
/// whose top-left is at `origin`.
///
/// Past the image's edges, which parallax can bring into the frame, the
/// overlay draws nothing, and so does the copy.
fn crop_rects(
  shown: &Rect,
  frame: &Rect,
  monitor: &Rect,
  parallax: f32,
  origin: (i32, i32),
) -> Option<(RECT, RECT)> {
  let (x, y) = parallax_crop_origin(frame, monitor, parallax);
  // Where on screen the image lies for this frame.
  let image = Rect::from_xy(
    frame.left - x,
    frame.top - y,
    monitor.width(),
    monitor.height(),
  );
  let shown = shown.intersection(&image)?;

  Some((
    shifted(&shown, (image.left, image.top)),
    shifted(&shown, origin),
  ))
}

/// A window's backdrop in each style it may be drawn in, of which one is
/// shown at a time, or two crossfading: per style, the part of the
/// monitor's behind the window, and over them all one copy of the window's
/// vignette.
///
/// All are registered up front, so a change of style, e.g. as focus moves
/// mid-scroll, crossfades between them rather than registering a new one,
/// whose window would have yet to be composited. The vignette is drawn at
/// full strength and its copy's opacity scaled to the strength of the
/// style shown, which is what the vignette's own opacity does.
struct BackdropCopy {
  /// The styles asked for, which `crops` holds those of that could be
  /// drawn.
  styles: Vec<BackdropOverlayParams>,
  /// In the order registered, so each draws over the ones before it.
  crops: Vec<CropCopy>,
  vignette: Option<VignetteCopy>,
  /// The window's rect and frame when carried, which its frame is mapped
  /// from as the window moves.
  window_rest: Rect,
  frame_rest: Rect,
  /// Indices into `crops` of the style drawn and of one it fades from,
  /// `t` of the way, if any. Settled, `from` is `current` and `t` is 1.
  current: Option<usize>,
  from: Option<usize>,
  t: f32,
  /// Whether it is drawn, and at what opacity when it is.
  is_shown: bool,
  opacity: u8,
  /// Where it was last placed.
  placement: Option<Placement>,
}

/// A window's vignette, with the copy of it.
struct VignetteCopy {
  /// Declared before `source`, so it is unregistered before that window
  /// goes.
  copy: OverlayCopy,
  source: VignetteSource,
}

impl BackdropCopy {
  /// Draws the backdrop of its window as `placement` places it.
  fn place(&mut self, placement: &Placement) {
    self.placement = Some(placement.clone());
    self.place_current();
  }

  /// Draws the style shown where the backdrop was last placed.
  fn place_current(&mut self) {
    let Some(placement) = &self.placement else {
      return;
    };
    let window_frame =
      placement.visible_frame.clone().unwrap_or_else(|| {
        map_rect(&self.frame_rest, &self.window_rest, &placement.frame)
      });
    // Rounded corners are scaled with the window's thumbnail, which a
    // window drawn 1:1 isn't.
    let scale = if placement.visible_frame.is_some() {
      (1.0, 1.0)
    } else {
      frame_scale(&self.frame_rest, &window_frame)
    };

    for index in [self.from, self.current].into_iter().flatten() {
      if let Some(crop) = self.crops.get_mut(index) {
        crop.place(&window_frame, scale, placement);
      }
    }

    let radius_of = |index: Option<usize>| {
      index
        .and_then(|index| self.crops.get(index))
        .map_or(0.0, |crop| crop.params.corner_radius)
    };
    let radius =
      lerp_f32(radius_of(self.from), radius_of(self.current), self.t);
    if let Some(vignette) = &mut self.vignette {
      let rows = vignette.copy.cut.rows(&window_frame, radius, scale);
      vignette.copy.place(placement, &rows);
    }
  }

  /// Draws the style `blend` fades to, `t` of the way over the one it
  /// fades from, of those carried, or none.
  #[allow(clippy::float_cmp)]
  fn show_style_blend(
    &mut self,
    blend: Option<&StyleBlend<BackdropOverlayParams>>,
  ) {
    let index = |params: &BackdropOverlayParams| {
      self.crops.iter().position(|crop| &crop.params == params)
    };
    let (from, current, t) = blend.map_or((None, None, 1.0), |blend| {
      crop_fade(index(&blend.from), index(&blend.to), blend.t)
    });
    if (from, current, t) == (self.from, self.current, self.t) {
      return;
    }

    let placed = [self.from, self.current];
    let adds_crop = [from, current]
      .into_iter()
      .any(|index| index.is_some() && !placed.contains(&index));
    self.from = from;
    self.current = current;
    self.t = t;
    if adds_crop {
      self.place_current();
    }
    self.apply_opacity();
  }

  /// How opaque each crop is drawn, as a share of the backdrop's opacity.
  ///
  /// Mid-fade, the lower of the two is drawn whole and the upper one by
  /// how far the fade is toward it: two opaque crops faded against each
  /// other would let what is behind them show through.
  fn crop_weights(&self) -> Vec<f32> {
    crop_weights(self.crops.len(), self.from, self.current, self.t)
  }

  /// Applies whether it is shown, its opacity and its styles to its
  /// thumbnails: those shown more first, so a change of style never
  /// leaves a frame with neither.
  fn apply_opacity(&mut self) {
    let opacity = if self.is_shown { self.opacity } else { 0 };
    let weights = self.crop_weights();

    let mut order = (0..self.crops.len()).collect::<Vec<_>>();
    order.sort_by(|a, b| weights[*b].total_cmp(&weights[*a]));
    for index in order {
      let alpha = scale_alpha(opacity, weights[index]);
      for thumbnail in &mut self.crops[index].thumbnails {
        let _ = thumbnail.set_opacity(alpha);
      }
    }

    let strength_of = |index: Option<usize>| {
      index
        .and_then(|index| self.crops.get(index))
        .map_or(0.0, |crop| vignette_strength(&crop.params))
    };
    let strength =
      lerp_f32(strength_of(self.from), strength_of(self.current), self.t);
    if let Some(vignette) = &mut self.vignette {
      let alpha = scale_alpha(opacity, strength);
      for thumbnail in &mut vignette.copy.thumbnails {
        let _ = thumbnail.set_opacity(alpha);
      }
    }
  }

  fn set_held(&mut self, held: bool) {
    for thumbnail in self.thumbnails_mut() {
      thumbnail.set_held(held);
    }
  }

  /// Whether each crop is cut as one carried now for a ring `ring_width`
  /// wide would be.
  fn is_cut_for(&self, ring_width: Option<f32>) -> bool {
    self
      .crops
      .iter()
      .all(|crop| crop.cut == Cut::of(&crop.params, ring_width))
  }

  /// Draws nothing, as one just carried: in no style, not shown, at no
  /// opacity, never placed.
  fn reset(&mut self) {
    self.current = None;
    self.from = None;
    self.t = 1.0;
    self.is_shown = false;
    self.opacity = 0;
    self.placement = None;
    self.apply_opacity();
    for thumbnail in self.thumbnails_mut() {
      thumbnail.hide();
    }
  }

  /// Its thumbnails in the order registered: the crops', then the
  /// vignette's.
  fn thumbnails_mut(&mut self) -> impl Iterator<Item = &mut Thumbnail> {
    self
      .crops
      .iter_mut()
      .flat_map(|crop| &mut crop.thumbnails)
      .chain(
        self
          .vignette
          .iter_mut()
          .flat_map(|vignette| &mut vignette.copy.thumbnails),
      )
  }

  /// [`thumbnails_mut`](Self::thumbnails_mut), each with its source.
  fn thumbnails(&self) -> impl Iterator<Item = (&Thumbnail, HWND)> {
    let crops = self.crops.iter().flat_map(|crop| {
      let source = crop.source.hwnd();
      crop
        .thumbnails
        .iter()
        .map(move |thumbnail| (thumbnail, source))
    });
    let vignette = self.vignette.iter().flat_map(|vignette| {
      let source = vignette.source.hwnd();
      vignette
        .copy
        .thumbnails
        .iter()
        .map(move |thumbnail| (thumbnail, source))
    });

    crops.chain(vignette)
  }
}

/// Whether a backdrop copy carried in `carried` styles, cut from sources
/// spanning `source_monitors`, can draw a window's backdrop in `styles` on
/// `monitor`: the same styles, on the same monitor. Its sources pick up a
/// changed wallpaper as they are put to use again (see
/// `BackdropSource::refresh`).
fn keeps_backdrop<'a>(
  carried: &[BackdropOverlayParams],
  source_monitors: impl IntoIterator<Item = &'a Rect>,
  styles: &[BackdropOverlayParams],
  monitor: &Rect,
) -> bool {
  same_set(carried, styles)
    && source_monitors.into_iter().all(|source| source == monitor)
}

/// The crops a fade from crop `from` to crop `to`, `t` of the way, draws,
/// as `(from, current, t)` for [`crop_weights`].
///
/// Settled on `to` once done, or when both are one crop: styles with the
/// same backdrop share a crop, which fading against itself would draw at
/// `t`, leaving the window without its backdrop at the fade's start.
fn crop_fade(
  from: Option<usize>,
  to: Option<usize>,
  t: f32,
) -> (Option<usize>, Option<usize>, f32) {
  if t < 1.0 && from != to {
    (from, to, t.max(0.0))
  } else {
    (to, to, 1.0)
  }
}

/// [`BackdropCopy::crop_weights`] of `count` crops, drawn in `current`'s
/// style, `t` of the way from `from`'s.
fn crop_weights(
  count: usize,
  from: Option<usize>,
  current: Option<usize>,
  t: f32,
) -> Vec<f32> {
  let mut weights = vec![0.0; count];
  let mut set = |index: usize, weight: f32| {
    if let Some(slot) = weights.get_mut(index) {
      *slot = weight;
    }
  };

  match (from, current) {
    (Some(from), Some(to)) if from != to => {
      let upper = from.max(to);
      set(from.min(to), 1.0);
      set(upper, if upper == to { t } else { 1.0 - t });
    }
    (_, Some(to)) => set(to, t),
    (Some(from), None) => set(from, 1.0 - t),
    (None, None) => {}
  }
  weights
}

/// Strength of the vignette `params` give, as the overlay composites it,
/// under its own opacity.
fn vignette_strength(params: &BackdropOverlayParams) -> f32 {
  (params.vignette * params.opacity).clamp(0.0, 1.0)
}

/// `alpha` scaled by `frac` (0.0–1.0).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn scale_alpha(alpha: u8, frac: f32) -> u8 {
  (f32::from(alpha) * frac.clamp(0.0, 1.0)).round() as u8
}

/// The copies of a window's ring and backdrop that a surrogate draws.
///
/// Must be dropped, or [`clear`](Self::clear)ed, before the surrogate's
/// own window is destroyed.
#[derive(Default)]
pub(crate) struct OverlayCopies {
  ring: Option<RingCopy>,
  backdrop: Option<BackdropCopy>,
  /// Over the backdrop and under the window, as the bar's strip reaches
  /// under the window's rounded corners.
  bar: Option<BarCopy>,
  /// What the bar is drawn at, opaque if `None` (see
  /// [`set_bar_opacity`](Self::set_bar_opacity)).
  bar_opacity: Option<u8>,
  fill: Option<FillCopy>,
  /// Over the fill and under the ring. Registered only at rest, in a
  /// ready peek, and drawing nothing until placed (see
  /// [`reserve_still`](Self::reserve_still)).
  still: Option<StillCopy>,
  /// Where they were last placed.
  placement: Option<Placement>,
  /// Whether they are all kept hidden, those registered from now on too
  /// (see [`set_held`](Self::set_held)).
  held: bool,
  /// The ring and fill of a ready peek, held and drawing nothing, kept
  /// where they stack until carried again (see
  /// [`set_aside`](Self::set_aside)).
  spare_ring: Option<RingCopy>,
  spare_fill: Option<FillCopy>,
}

impl OverlayCopies {
  /// Copies kept hidden until [`set_held`](Self::set_held) lets them go.
  pub(crate) fn held() -> Self {
    Self {
      held: true,
      ..Self::default()
    }
  }

  /// Keeps every copy hidden, whatever it is set to draw, or lets them
  /// draw that again: for a surrogate hidden on a window it shares with
  /// others, which can't hide the window (see `PeekSurface`).
  pub(crate) fn set_held(&mut self, held: bool) {
    if self.held == held {
      return;
    }

    self.held = held;
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.set_held(held);
    }
    if let Some(bar) = &mut self.bar {
      bar.thumbnail.set_held(held);
    }
    if let Some(fill) = &mut self.fill {
      fill.set_held(held);
    }
    if let Some(still) = &mut self.still {
      still.thumbnail.set_held(held);
    }
    if let Some(ring) = &mut self.ring {
      ring.set_held(held);
    }
  }

  /// Draws the tab bar `source` at `place` beside its window on `dest`
  /// from now on, where the others were last placed if they were. Returns
  /// whether it registered the copy anew: the caller then registers the
  /// window's own thumbnail over it (see
  /// `NativeSurrogate::raise_thumbnail`)
  /// and [`raise_above_window`](Self::raise_above_window). Called again
  /// with the same `source`, only updates its place.
  pub(crate) fn carry_bar(
    &mut self,
    dest: HWND,
    source: HWND,
    place: TabBarPlace,
  ) -> bool {
    if let Some(bar) =
      self.bar.as_mut().filter(|bar| bar.source == source.0)
    {
      bar.place = place;
      if let Some(placement) = &self.placement {
        bar.place(placement);
      }
      return false;
    }

    self.bar = None;
    let Some(thumbnail) = self.register_hidden(dest, source) else {
      return false;
    };
    let mut bar = BarCopy {
      thumbnail,
      source: source.0,
      place,
      opacity: self.bar_opacity.unwrap_or(u8::MAX),
    };
    if let Some(placement) = &self.placement {
      bar.place(placement);
    }
    self.bar = Some(bar);
    true
  }

  pub(crate) fn carries_bar(&self) -> bool {
    self.bar.is_some()
  }

  /// Stops drawing the tab bar.
  pub(crate) fn drop_bar(&mut self) {
    self.bar = None;
  }

  /// Draws the tab bar at `opacity` from now on, a copy carried later
  /// too, e.g. as its window fades in or out with a workspace.
  pub(crate) fn set_bar_opacity(&mut self, opacity: u8) {
    self.bar_opacity = Some(opacity);
    let Some(bar) = self.bar.as_mut().filter(|bar| bar.opacity != opacity)
    else {
      return;
    };
    bar.opacity = opacity;
    if let Some(placement) = &self.placement {
      bar.place(placement);
    }
  }

  /// Registers the fill, then the ring, anew over everything on `dest`,
  /// once the window's own thumbnail went over them.
  pub(crate) fn raise_above_window(&mut self, dest: HWND) {
    if self.fill.is_some() {
      self.raise_fill(dest);
    } else {
      self.raise_ring(dest);
    }
  }

  /// Draws the ring of `source`, an overlay window at `rest` around a
  /// window at `window_rest`, on `dest` from now on, where the others were
  /// last placed if they were: whole, or with `corner_reach` (see
  /// `NativeBorderOverlay::corner_reach`), in cells. Called again with the
  /// same `source`, only updates where the two are, e.g. for a width
  /// change that resized the ring, and how it is cut. Returns whether it
  /// does.
  ///
  /// A copy taken up or registered here is drawn at `opacity` from the
  /// start, so it needs no second update per part to get there.
  pub(crate) fn carry_ring(
    &mut self,
    dest: HWND,
    source: HWND,
    rest: &Rect,
    window_rest: &Rect,
    corner_reach: Option<i32>,
    opacity: u8,
  ) -> bool {
    if let Some(ring) =
      self.ring.as_mut().filter(|ring| ring.source == source.0)
    {
      ring.rest = rest.clone();
      ring.window_rest = window_rest.clone();
      if ring.corner_reach != corner_reach {
        ring.register_anew(
          dest,
          corner_reach,
          self.placement.as_ref(),
          self.held,
        );
      }
      return true;
    }

    // A ready peek's ring, still registered where it stacks, is drawn as
    // one registered now would be; one of another overlay or cut goes.
    if let Some(mut ring) = self.spare_ring.take().filter(|ring| {
      keeps_ring(ring.source, source.0, &ring.part_kinds(), corner_reach)
    }) {
      ring.rest = rest.clone();
      ring.window_rest = window_rest.clone();
      ring.corner_reach = corner_reach;
      let looks =
        ring.looks(corner_reach, self.placement.as_ref(), opacity);
      for ((_, thumbnail), (_, look)) in ring.parts.iter_mut().zip(looks) {
        let _ = thumbnail.set(look);
      }
      ring.set_held(self.held);
      self.ring = Some(ring);
      return true;
    }

    let ring = RingCopy {
      parts: Vec::new(),
      source: source.0,
      rest: rest.clone(),
      window_rest: window_rest.clone(),
      corner_reach,
    };
    let looks = ring.looks(corner_reach, self.placement.as_ref(), opacity);
    self.ring = register_all(dest, source, looks, self.held)
      .map(|parts| RingCopy { parts, ..ring });
    self.ring.is_some()
  }

  /// Whether the spare ring (see [`reserve_ring`](Self::reserve_ring))
  /// copies `source` cut by `corner_reach`.
  pub(crate) fn keeps_spare_ring(
    &self,
    source: HWND,
    corner_reach: Option<i32>,
  ) -> bool {
    self.spare_ring.as_ref().is_some_and(|ring| {
      keeps_ring(ring.source, source.0, &ring.part_kinds(), corner_reach)
    })
  }

  /// Registers a copy of the ring of `source`, cut by `corner_reach`, on
  /// `dest` now, held and drawing nothing, as the spare
  /// [`carry_ring`](Self::carry_ring) takes: so it stacks right over what
  /// is registered there so far, as a ready peek's does, rather than over
  /// whatever comes before it is carried. A spare that already draws it
  /// is kept. Returns whether there is one; none once a ring is carried.
  pub(crate) fn reserve_ring(
    &mut self,
    dest: HWND,
    source: HWND,
    corner_reach: Option<i32>,
  ) -> bool {
    if self.ring.is_some() {
      return false;
    }
    if self.spare_ring.as_ref().is_some_and(|ring| {
      keeps_ring(ring.source, source.0, &ring.part_kinds(), corner_reach)
    }) {
      return true;
    }

    // Where the two are is set as it is carried.
    let looks = RingPart::all(corner_reach)
      .into_iter()
      .map(|part| (part, Look::default()))
      .collect();
    self.spare_ring =
      register_all(dest, source, looks, true).map(|parts| RingCopy {
        parts,
        source: source.0,
        rest: Rect::from_ltrb(0, 0, 0, 0),
        window_rest: Rect::from_ltrb(0, 0, 0, 0),
        corner_reach,
      });
    self.spare_ring.is_some()
  }

  /// Cuts the ring copy by `corner_reach` from now on, as
  /// [`carry_ring`](Self::carry_ring) does, leaving where it is as it is.
  pub(crate) fn cut_ring(
    &mut self,
    dest: HWND,
    corner_reach: Option<i32>,
  ) {
    if let Some(ring) = self
      .ring
      .as_mut()
      .filter(|ring| ring.corner_reach != corner_reach)
    {
      ring.register_anew(
        dest,
        corner_reach,
        self.placement.as_ref(),
        self.held,
      );
    }
  }

  /// Where the ring's window was when it was last carried.
  pub(crate) fn ring_rest(&self) -> Option<&Rect> {
    self.ring.as_ref().map(|ring| &ring.rest)
  }

  pub(crate) fn carries_ring(&self) -> bool {
    self.ring.is_some()
  }

  /// Registers the ring copy on `dest` anew as it is, so it stacks above
  /// thumbnails registered there since. The new one goes up before the
  /// old one goes, so no composition shows neither.
  pub(crate) fn raise_ring(&mut self, dest: HWND) {
    let _scope = crate::perf::scope(crate::perf::Stage::RingRaise);
    if let Some(ring) = &mut self.ring {
      ring.register_anew(dest, ring.corner_reach, None, self.held);
    }
  }

  /// Draws the backdrops `styles` give a window at `window_rest`, with its
  /// frame at `frame`, on `monitor`, on `dest` from now on, in whichever
  /// of them [`show_backdrop_blend`](Self::show_backdrop_blend) picks,
  /// once [`show_backdrop`](Self::show_backdrop) says so. Rounded corners
  /// are cut as [`Cut::of`] says, under a ring `ring_width` wide. Returns
  /// whether it does; the same `styles` and cut again keep what is drawn.
  ///
  /// Before anything else is registered on `dest`, as it goes under the
  /// window: the caller then registers the window's own thumbnail anew,
  /// on top (see `NativeSurrogate::raise_thumbnail`).
  pub(crate) fn carry_backdrop(
    &mut self,
    dest: HWND,
    styles: &[BackdropOverlayParams],
    ring_width: Option<f32>,
    monitor: &Rect,
    window_rest: &Rect,
    frame: &Rect,
  ) -> bool {
    if self.carries_backdrop_styles(styles, ring_width) {
      return true;
    }
    // A copy replaced mid-motion leaves frames without it: logged to tell
    // a rebuild on every focus change from one per motion.
    tracing::debug!(
      "Backdrop copy carried in {} styles, ring {ring_width:?}, replacing \
       one: {}.",
      styles.len(),
      self.backdrop.is_some(),
    );

    // Unregistered before the new ones are, so they don't stack under
    // them.
    let (is_shown, opacity, blend, placement) = self
      .backdrop
      .take()
      .map_or((false, 0, None, None), |backdrop| {
        let params = |index: Option<usize>| {
          index
            .and_then(|index| backdrop.crops.get(index))
            .map(|crop| crop.params)
        };
        let blend = StyleBlend::between(
          params(backdrop.from),
          params(backdrop.current),
          backdrop.t,
          |params| BackdropOverlayParams {
            opacity: 0.0,
            ..params
          },
        );
        (
          backdrop.is_shown,
          backdrop.opacity,
          blend,
          backdrop.placement,
        )
      });

    let mut crops = Vec::<CropCopy>::new();
    for &params in styles {
      if crops.iter().any(|crop| crop.params == params) {
        continue;
      }

      let source = match BackdropSource::acquire(monitor, params) {
        Ok(source) => source,
        Err(err) => {
          tracing::warn!("Failed to draw a window's backdrop: {err}");
          continue;
        }
      };
      let cut = Cut::of(&params, ring_width);
      if let Some(thumbnails) =
        self.register_rows(dest, source.hwnd(), cut)
      {
        crops.push(CropCopy {
          thumbnails,
          source,
          params,
          cut,
        });
      }
    }
    if crops.is_empty() {
      return false;
    }

    let vignette = self.carry_vignette(dest, &crops, window_rest, frame);

    let mut backdrop = BackdropCopy {
      styles: styles.to_vec(),
      crops,
      vignette,
      window_rest: window_rest.clone(),
      frame_rest: frame.clone(),
      current: None,
      from: None,
      t: 1.0,
      is_shown,
      opacity,
      placement,
    };
    backdrop.show_style_blend(blend.as_ref());
    self.backdrop = Some(backdrop);
    self.raise_fill(dest);
    true
  }

  /// A copy of the vignette of a window at `window_rest`, its frame at
  /// `frame`, under `crops` on `dest`, if any of them has one: cut in as
  /// many rows as the finest crop, following whichever corners are drawn
  /// (see `BackdropCopy::place_current`).
  fn carry_vignette(
    &self,
    dest: HWND,
    crops: &[CropCopy],
    window_rest: &Rect,
    frame: &Rect,
  ) -> Option<VignetteCopy> {
    let cut = crops
      .iter()
      .filter_map(|crop| match crop.cut {
        Cut::Rows(bands) => Some(bands),
        Cut::Whole => None,
      })
      .max()
      .map_or(Cut::Whole, Cut::Rows);
    if !crops
      .iter()
      .any(|crop| vignette_strength(&crop.params) > 0.0)
    {
      return None;
    }

    let source = VignetteSource::create(frame, 1.0)
      .inspect_err(|err| {
        tracing::warn!("Failed to draw a window's vignette: {err}");
      })
      .ok()?;
    let thumbnails = self.register_rows(dest, source.hwnd(), cut)?;

    Some(VignetteCopy {
      copy: OverlayCopy {
        thumbnails,
        cut,
        rest: source.rect().clone(),
        window_rest: window_rest.clone(),
      },
      source,
    })
  }

  /// Registers a hidden thumbnail of `source` on `dest`, held while these
  /// copies are.
  fn register_hidden(
    &self,
    dest: HWND,
    source: HWND,
  ) -> Option<Thumbnail> {
    Thumbnail::register_held(dest, source, Look::default(), self.held)
  }

  /// [`register_hidden`](Self::register_hidden) once per row of `cut`, in
  /// order, or none if any fails.
  fn register_rows(
    &self,
    dest: HWND,
    source: HWND,
    cut: Cut,
  ) -> Option<Vec<Thumbnail>> {
    (0..cut.thumbnails())
      .map(|_| self.register_hidden(dest, source))
      .collect()
  }

  pub(crate) fn carries_backdrop(&self) -> bool {
    self.backdrop.is_some()
  }

  /// Whether the backdrop is drawn in exactly `styles`, cut for a ring
  /// `ring_width` wide (see [`Cut::of`]).
  pub(crate) fn carries_backdrop_styles(
    &self,
    styles: &[BackdropOverlayParams],
    ring_width: Option<f32>,
  ) -> bool {
    self.backdrop.as_ref().is_some_and(|backdrop| {
      same_set(&backdrop.styles, styles) && backdrop.is_cut_for(ring_width)
    })
  }

  /// Draws the backdrop in the style `blend` fades to, over the one it
  /// fades from, from now on, of those carried, or in none.
  pub(crate) fn show_backdrop_blend(
    &mut self,
    blend: Option<&StyleBlend<BackdropOverlayParams>>,
  ) {
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.show_style_blend(blend);
    }
  }

  /// Draws the backdrop or not from now on.
  pub(crate) fn show_backdrop(&mut self, is_shown: bool) {
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.is_shown = is_shown;
      backdrop.apply_opacity();
    }
  }

  /// Draws the backdrop, while shown, at `opacity`, independently of the
  /// ring.
  pub(crate) fn set_backdrop_opacity(&mut self, opacity: u8) {
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.opacity = opacity;
      backdrop.apply_opacity();
    }
  }

  /// Moves the backdrop's vignette over the window's `frame` while the
  /// window is at `window_rest`, which the backdrop then follows from.
  pub(crate) fn move_backdrop(
    &mut self,
    window_rest: &Rect,
    frame: &Rect,
  ) {
    let Some(backdrop) = &mut self.backdrop else {
      return;
    };

    backdrop.window_rest = window_rest.clone();
    backdrop.frame_rest = frame.clone();

    if let Some(vignette) = &mut backdrop.vignette {
      if let Err(err) = vignette.source.set_frame(frame) {
        tracing::warn!("Failed to move a window's vignette: {err}");
      }
      vignette.copy.rest = vignette.source.rect().clone();
      vignette.copy.window_rest = window_rest.clone();
    }
  }

  /// Covers the part of the window's frame its content does not reach in
  /// `colors` from now on, once [`place_fill`](Self::place_fill) says
  /// where: two strips over the backdrop, under the ring. Over the
  /// window's own thumbnail too, which they only reach into by the rows
  /// its hidden border leaves see-through (see `fill_start`). Returns
  /// whether it does; strips already drawn stay, in `colors`.
  pub(crate) fn carry_fill(
    &mut self,
    dest: HWND,
    colors: &Arc<EdgeColors>,
  ) -> bool {
    self.take_spare_fill();
    if let Some(fill) = &self.fill {
      if let Err(err) = fill.source.set_colors(colors) {
        tracing::warn!("Failed to recolor a window's fill: {err}");
      }
      return true;
    }

    let source = match FillSource::acquire(colors) {
      Ok(source) => source,
      Err(err) => {
        tracing::warn!("Failed to draw a window's fill: {err}");
        return false;
      }
    };
    let (Some(right), Some(bottom)) = (
      Thumbnail::register_held(
        dest,
        source.hwnd(),
        Look::default(),
        self.held,
      ),
      Thumbnail::register_held(
        dest,
        source.hwnd(),
        Look::default(),
        self.held,
      ),
    ) else {
      return false;
    };

    self.fill = Some(FillCopy {
      right,
      bottom,
      source,
      is_shown: false,
      opacity: (0, 0),
    });
    // A spare ring is under the new strips now: it is registered anew
    // over them as it is carried.
    self.spare_ring = None;
    self.still = None;
    self.raise_ring(dest);
    true
  }

  /// Draws the fill set aside, if any, in place of a new one: still
  /// registered under its ring, it is drawn as one registered now would
  /// be.
  fn take_spare_fill(&mut self) {
    if self.fill.is_none() {
      if let Some(mut fill) = self.spare_fill.take() {
        fill.set_held(self.held);
        self.fill = Some(fill);
      }
    }
  }

  /// Registers on `dest`, held and drawing nothing, a fill in `colors` and
  /// over it a copy of `window` to freeze, for a ready peek's next resize
  /// to [take](Self::take_still). Before
  /// [`reserve_ring`](Self::reserve_ring), which goes over them.
  pub(crate) fn reserve_still(
    &mut self,
    dest: HWND,
    window: HWND,
    colors: &Arc<EdgeColors>,
  ) {
    if !self.carry_fill(dest, colors) {
      return;
    }

    self.spare_fill = self.fill.take();
    self.still =
      self
        .register_hidden(dest, window)
        .map(|thumbnail| StillCopy {
          thumbnail,
          source: window.0,
          is_frozen: false,
        });
  }

  /// Has the reserved copy of the window drawn for a resize, with the fill
  /// reserved under it, which then keep their places if all are registered
  /// anew. Returns whether there is one, yet to be frozen.
  pub(crate) fn take_still(&mut self) -> bool {
    let can_freeze =
      self.still.as_ref().is_some_and(|still| !still.is_frozen);
    if can_freeze {
      self.take_spare_fill();
    }
    can_freeze
  }

  /// Whether it has a copy of the window to freeze, or frozen.
  pub(crate) fn has_still(&self) -> bool {
    self.still.is_some()
  }

  pub(crate) fn has_frozen_still(&self) -> bool {
    self.still.as_ref().is_some_and(|still| still.is_frozen)
  }

  /// Draws the copy of the window at `rects`, its
  /// `(rcSource, rcDestination)`, or not at all with none.
  pub(crate) fn place_still(&mut self, rects: Option<(RECT, RECT)>) {
    let Some(still) = &mut self.still else {
      return;
    };

    match rects {
      Some((source, dest)) => {
        let _ = still.thumbnail.show(source, dest);
      }
      None => still.thumbnail.hide(),
    }
  }

  pub(crate) fn set_still_opacity(&mut self, opacity: u8) {
    if let Some(still) = &mut self.still {
      let _ = still.thumbnail.set_opacity(opacity);
    }
  }

  /// Keeps the picture the copy of the window shows (see
  /// `Thumbnail::freeze`). Returns whether it does: not for one that is
  /// hidden, which shows none.
  pub(crate) fn freeze_still(&mut self) -> bool {
    let is_held = self.held;
    let Some(still) = self
      .still
      .as_mut()
      .filter(|still| !is_held && still.thumbnail.look().visible)
    else {
      return false;
    };

    match still.thumbnail.freeze() {
      Ok(()) => {
        still.is_frozen = true;
        true
      }
      Err(err) => {
        tracing::warn!("Failed to freeze a window's picture: {err}");
        false
      }
    }
  }

  /// Unregisters the copy of the window, e.g. once something it must stack
  /// above was registered anew.
  pub(crate) fn drop_still(&mut self) {
    self.still = None;
  }

  /// Draws the fill around content covering `covered` of the window's
  /// visible frame at `frame`, cut at `clip`, into a surrogate whose
  /// top-left is at `origin`: while shown, at `opacity` right of the
  /// content and under it. Not at the window's alpha, as its color is
  /// sampled off the screen, already blended with what is behind a
  /// see-through window.
  pub(crate) fn place_fill(
    &mut self,
    frame: &Rect,
    covered: (i32, i32),
    opacity: (u8, u8),
    clip: &Rect,
    origin: (i32, i32),
  ) {
    if let Some(fill) = &mut self.fill {
      fill.place(frame, covered, opacity, clip, origin);
    }
  }

  /// Draws the fill or not from now on.
  pub(crate) fn show_fill(&mut self, is_shown: bool) {
    if let Some(fill) = &mut self.fill {
      fill.is_shown = is_shown;
      fill.apply_opacity();
    }
  }

  /// Registers the fill strips on `dest` anew as they are, so they stack
  /// above thumbnails registered there since, then the ring above them.
  fn raise_fill(&mut self, dest: HWND) {
    let Some(fill) = &mut self.fill else {
      return;
    };

    let source = fill.source.hwnd();
    if let (Some(right), Some(bottom)) = (
      Thumbnail::register_held(
        dest,
        source,
        *fill.right.look(),
        self.held,
      ),
      Thumbnail::register_held(
        dest,
        source,
        *fill.bottom.look(),
        self.held,
      ),
    ) {
      fill.right = right;
      fill.bottom = bottom;
      self.raise_ring(dest);
    }
  }

  /// Draws the ring and backdrop with their window, now at `frame`, cut
  /// at `clip`, into a surrogate whose top-left is at `origin`.
  pub(crate) fn place(
    &mut self,
    frame: &Rect,
    clip: &Rect,
    origin: (i32, i32),
  ) {
    let placement = Placement {
      frame: frame.clone(),
      clip: clip.clone(),
      origin,
      visible_frame: None,
    };

    if let Some(ring) = &mut self.ring {
      ring.place(&placement);
    }
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.place(&placement);
    }
    if let Some(bar) = &mut self.bar {
      bar.place(&placement);
    }
    self.placement = Some(placement);
  }

  /// Draws the backdrop with its window, now at `frame`, its visible frame
  /// at `visible_frame` if known exactly, cut at `clip`, into a surrogate
  /// whose top-left is at `origin`. The ring follows on
  /// [`place_ring`](Self::place_ring).
  pub(crate) fn place_backdrop(
    &mut self,
    frame: &Rect,
    visible_frame: Option<&Rect>,
    clip: &Rect,
    origin: (i32, i32),
  ) {
    let placement = Placement {
      frame: frame.clone(),
      clip: clip.clone(),
      origin,
      visible_frame: visible_frame.cloned(),
    };

    if let Some(backdrop) = &mut self.backdrop {
      backdrop.place(&placement);
    }
    if let Some(bar) = &mut self.bar {
      bar.place(&placement);
    }
    self.placement = Some(placement);
  }

  /// Draws the ring where the backdrop was last placed.
  pub(crate) fn place_ring(&mut self) {
    if let (Some(ring), Some(placement)) =
      (&mut self.ring, &self.placement)
    {
      ring.place(placement);
    }
  }

  /// Draws the ring and backdrop at `opacity`.
  pub(crate) fn set_opacity(&mut self, opacity: u8) {
    self.set_ring_opacity(opacity);
    self.set_backdrop_opacity(opacity);
  }

  /// Draws the ring at `opacity`, independently of the backdrop.
  pub(crate) fn set_ring_opacity(&mut self, opacity: u8) {
    if let Some(ring) = &mut self.ring {
      ring.set_opacity(opacity);
    }
  }

  /// Brings the ring copy to full opacity.
  pub(crate) fn cover_ring(&mut self) {
    if let Some(ring) = &mut self.ring {
      ring.set_opacity(u8::MAX);
    }
  }

  pub(crate) fn hide_ring(&mut self) {
    if let Some(ring) = &mut self.ring {
      ring.hide();
    }
  }

  /// Unregisters them all, before the window they are drawn on goes.
  pub(crate) fn clear(&mut self) {
    self.ring = None;
    self.backdrop = None;
    self.bar = None;
    self.fill = None;
    self.still = None;
    self.placement = None;
    self.spare_ring = None;
    self.spare_fill = None;
  }

  /// Keeps them registered, held and drawing nothing, as a fresh peek's
  /// would be before its motion carries them: the backdrop as just
  /// carried, the ring and fill set aside until carried again (see
  /// [`carry_ring`](Self::carry_ring) and
  /// [`carry_fill`](Self::carry_fill)), and the copy of the window to
  /// freeze unless it was. For a hidden hosted peek, kept for its tile's
  /// next motion.
  pub(crate) fn set_aside(&mut self) {
    self.set_held(true);
    self.still = self.still.take().filter(|still| !still.is_frozen);
    self.place_still(None);
    // Carried anew by whatever draws the bar next.
    self.bar = None;
    if let Some(backdrop) = &mut self.backdrop {
      backdrop.reset();
    }
    if let Some(mut fill) = self.fill.take() {
      fill.reset();
      self.spare_fill = Some(fill);
    }
    if let Some(ring) = self.ring.take() {
      self.spare_ring = Some(ring);
    }
    self.placement = None;
  }

  /// Keeps the backdrop for a window at `window_rest`, its frame at
  /// `frame`, to be drawn in `styles` on `monitor` (given with any
  /// `styles`) under a ring `ring_width` wide, if it can (see
  /// [`keeps_backdrop`]), as [`carry_backdrop`](Self::carry_backdrop)
  /// would carry it there; else drops it. Returns whether nothing is to
  /// be registered anew for it: kept, or none carried nor wanted.
  pub(crate) fn reclaim_backdrop(
    &mut self,
    styles: &[BackdropOverlayParams],
    ring_width: Option<f32>,
    monitor: Option<&Rect>,
    window_rest: &Rect,
    frame: &Rect,
  ) -> bool {
    let Some(backdrop) = &self.backdrop else {
      return styles.is_empty();
    };

    let keeps = monitor.is_some_and(|monitor| {
      keeps_backdrop(
        &backdrop.styles,
        backdrop.crops.iter().map(|crop| crop.source.monitor()),
        styles,
        monitor,
      )
    }) && backdrop.is_cut_for(ring_width);
    if !keeps {
      self.backdrop = None;
      return styles.is_empty();
    }

    for crop in &backdrop.crops {
      crop.source.refresh();
    }
    self.move_backdrop(window_rest, frame);
    true
  }

  /// Drops the ring and fill set aside (see
  /// [`set_aside`](Self::set_aside)), e.g. once something they must
  /// stack above is registered anew. With a fill, so does a reserved copy
  /// of the window over it: a new fill would go over that.
  pub(crate) fn drop_spares(&mut self) {
    self.spare_ring = None;
    if self.spare_fill.take().is_some() {
      self.still = None;
    }
  }

  /// The registration orders (see `Thumbnail::order`) of every copy
  /// registered, those set aside too: held, they still stack where they
  /// were registered.
  pub(crate) fn orders(&self) -> impl Iterator<Item = u64> + '_ {
    let backdrop = self.backdrop.iter().flat_map(|backdrop| {
      backdrop.thumbnails().map(|(thumbnail, _)| thumbnail)
    });
    let bar = self.bar.iter().map(|bar| &bar.thumbnail);
    let fills = self
      .fill
      .iter()
      .chain(&self.spare_fill)
      .flat_map(|fill| [&fill.right, &fill.bottom]);
    let still = self.still.iter().map(|still| &still.thumbnail);
    let rings =
      self.ring.iter().chain(&self.spare_ring).flat_map(|ring| {
        ring.parts.iter().map(|(_, thumbnail)| thumbnail)
      });

    backdrop
      .chain(bar)
      .chain(fills)
      .chain(still)
      .chain(rings)
      .map(Thumbnail::order)
  }

  /// Second thumbnails of the backdrop's, then of the tab bar's,
  /// registered held on `dest` over everything there, for
  /// [`put_backdrop_anew`](Self::put_backdrop_anew). `None` if any
  /// registration failed.
  pub(crate) fn backdrop_held_anew(&self, dest: HWND) -> Option<Anew> {
    let backdrop = held_anew(
      dest,
      self
        .backdrop
        .iter()
        .flat_map(BackdropCopy::thumbnails)
        .collect(),
    )?;
    let bar = held_anew(
      dest,
      self
        .bar
        .iter()
        .map(|bar| (&bar.thumbnail, HWND(bar.source)))
        .collect(),
    )?;

    Some(Anew {
      backdrop,
      bar,
      ..Anew::default()
    })
  }

  /// Second thumbnails of the fill's, of the window's copy, then of the
  /// ring's, registered held on `dest` over everything there, into `anew`.
  /// `None` if any registration failed. The window's copy must not be
  /// frozen: its second would show the window as it is now.
  pub(crate) fn above_window_held_anew(
    &self,
    dest: HWND,
    anew: Anew,
  ) -> Option<Anew> {
    let fill = held_anew(
      dest,
      self
        .fill
        .iter()
        .flat_map(|fill| {
          let source = fill.source.hwnd();
          [(&fill.right, source), (&fill.bottom, source)]
        })
        .collect(),
    )?;
    let still = held_anew(
      dest,
      self
        .still
        .iter()
        .map(|still| (&still.thumbnail, HWND(still.source)))
        .collect(),
    )?;
    let ring = held_anew(
      dest,
      self
        .ring
        .iter()
        .flat_map(|ring| {
          let source = HWND(ring.source);
          ring
            .parts
            .iter()
            .map(move |(_, thumbnail)| (thumbnail, source))
        })
        .collect(),
    )?;

    Some(Anew {
      fill,
      still,
      ring,
      ..anew
    })
  }

  /// Draws the ring's, the window's copy's, then the fill's, second
  /// thumbnails of `anew` in place of theirs, each part's let go before
  /// its old ones go.
  pub(crate) fn put_above_window_anew(&mut self, anew: &mut Anew) {
    let held = self.held;
    if let Some(ring) = &mut self.ring {
      put_all(
        ring.parts.iter_mut().map(|(_, thumbnail)| thumbnail),
        std::mem::take(&mut anew.ring),
        held,
      );
    }
    if let Some(still) = &mut self.still {
      put_all(
        [&mut still.thumbnail],
        std::mem::take(&mut anew.still),
        held,
      );
    }
    if let Some(fill) = &mut self.fill {
      put_all(
        [&mut fill.right, &mut fill.bottom],
        std::mem::take(&mut anew.fill),
        held,
      );
    }
  }

  /// Draws the tab bar's, then the backdrop's, second thumbnails of `anew`
  /// in place of their own, each let go before its own goes.
  pub(crate) fn put_backdrop_anew(&mut self, anew: Anew) {
    let held = self.held;
    if let Some(bar) = &mut self.bar {
      put_all([&mut bar.thumbnail], anew.bar, held);
    }
    if let Some(backdrop) = &mut self.backdrop {
      put_all(backdrop.thumbnails_mut(), anew.backdrop, held);
    }
  }
}

/// Second thumbnails of copies, each part's in the order its own were
/// registered (see `OverlayCopies::backdrop_held_anew`).
#[derive(Default)]
pub(crate) struct Anew {
  backdrop: Vec<Thumbnail>,
  bar: Vec<Thumbnail>,
  fill: Vec<Thumbnail>,
  still: Vec<Thumbnail>,
  ring: Vec<Thumbnail>,
}

/// A second thumbnail of each of `thumbnails`, of the source given with
/// it, registered held on `dest` in order, or none if any fails.
fn held_anew(
  dest: HWND,
  thumbnails: Vec<(&Thumbnail, HWND)>,
) -> Option<Vec<Thumbnail>> {
  thumbnails
    .into_iter()
    .map(|(thumbnail, source)| thumbnail.held_anew(dest, source))
    .collect()
}

/// Lets each of `anew` go, `held` or not, then puts it in place of the
/// thumbnail of `slots` it copies, which goes.
fn put_all<'a>(
  slots: impl IntoIterator<Item = &'a mut Thumbnail>,
  mut anew: Vec<Thumbnail>,
  held: bool,
) {
  for thumbnail in &mut anew {
    thumbnail.set_held(held);
  }
  for (slot, thumbnail) in slots.into_iter().zip(anew) {
    *slot = thumbnail;
  }
}

/// Whether `a` and `b` hold the same items, ignoring order and repeats.
fn same_set<T: PartialEq>(a: &[T], b: &[T]) -> bool {
  a.iter().all(|item| b.contains(item))
    && b.iter().all(|item| a.contains(item))
}

/// `(rcSource, rcDestination)` drawing a copy that rests at `copy_rest`,
/// around a window resting at `window_rest`, with that window now at
/// `frame`, cut at `clip`, into a surrogate whose top-left is at `origin`.
/// `None` when nothing is left.
///
/// The copy is stretched along with the window, which a window resized as
/// it moves is too.
pub(crate) fn copy_rects(
  copy_rest: &Rect,
  window_rest: &Rect,
  frame: &Rect,
  clip: &Rect,
  origin: (i32, i32),
) -> Option<(RECT, RECT)> {
  let copy_frame = map_rect(copy_rest, window_rest, frame);
  let visible = copy_frame.intersection(clip)?;

  placed_rects(
    &copy_frame,
    &visible,
    (copy_rest.width(), copy_rest.height()),
    RECT::default(),
    origin,
  )
}

/// `(rcSource, rcDestination)` drawing `part` of a ring copy that rests at
/// `copy_rest`, around a window resting at `window_rest`, with that window
/// now at `frame`, cut at `clip`, into a surrogate whose top-left is at
/// `origin`. `None` when nothing of it is left.
///
/// The whole ring is scaled with its window (see [`copy_rects`]). Cut
/// into cells, it keeps its distance from each edge of the window, its
/// corners, `corner_reach` in from its outer edge, drawn 1:1 and its edges
/// stretched between them, so its width and corners never change.
/// A ring smaller than two corners has them cut to half its size.
fn ring_part_rects(
  part: RingPart,
  copy_rest: &Rect,
  window_rest: &Rect,
  frame: &Rect,
  clip: &Rect,
  origin: (i32, i32),
  corner_reach: i32,
) -> Option<(RECT, RECT)> {
  let RingPart::Cell(column, row) = part else {
    return copy_rects(copy_rest, window_rest, frame, clip, origin);
  };

  let outer = Rect::from_ltrb(
    frame.left - (window_rest.left - copy_rest.left),
    frame.top - (window_rest.top - copy_rest.top),
    frame.right + (copy_rest.right - window_rest.right),
    frame.bottom + (copy_rest.bottom - window_rest.bottom),
  );
  let (src_x, dst_x) = band_span(
    column,
    copy_rest.width(),
    (outer.left, outer.right),
    corner_reach,
  )?;
  let (src_y, dst_y) = band_span(
    row,
    copy_rest.height(),
    (outer.top, outer.bottom),
    corner_reach,
  )?;

  let source = RECT {
    left: src_x.0,
    top: src_y.0,
    right: src_x.1,
    bottom: src_y.1,
  };
  let dest = Rect::from_ltrb(dst_x.0, dst_y.0, dst_x.1, dst_y.1);
  let visible = dest.intersection(clip)?;

  clip_rects(source, shifted(&dest, origin), &shifted(&visible, origin))
}

/// The span `band` covers along one axis of a ring `length` long at rest,
/// in its own coordinates, and drawn from `drawn.0` to `drawn.1`, with
/// corners `corner` long: `(source, destination)`, or `None` for one of no
/// length.
fn band_span(
  band: Band,
  length: i32,
  drawn: (i32, i32),
  corner: i32,
) -> Option<((i32, i32), (i32, i32))> {
  let corner = corner.min(length / 2).min((drawn.1 - drawn.0) / 2).max(0);

  let spans = match band {
    Band::Start => ((0, corner), (drawn.0, drawn.0 + corner)),
    Band::Middle => (
      (corner, length - corner),
      (drawn.0 + corner, drawn.1 - corner),
    ),
    Band::End => ((length - corner, length), (drawn.1 - corner, drawn.1)),
  };

  let ((src_from, src_to), (dst_from, dst_to)) = spans;
  (src_to > src_from && dst_to > dst_from).then_some(spans)
}

/// Where the fill's two strips go, as `rcDestination`s, around content
/// drawn from the top-left of a frame at `frame`, covering `covered` of
/// it, cut at `clip`, into a surrogate whose top-left is at `origin`:
/// one right of the content, the frame's height, and one under it. That
/// is as wide as the content if `is_even`, both drawn at one opacity, so
/// the two never overlap, else the frame's width, so the corner is covered
/// as one fades in and the other out. Each reaches under the content's
/// trailing edge (see `fill_start`), and is `None` where the content
/// reaches the frame's edge or none of it is inside the clip.
fn fill_strips(
  frame: &Rect,
  covered: (i32, i32),
  is_even: bool,
  clip: &Rect,
  origin: (i32, i32),
) -> [Option<RECT>; 2] {
  let start = fill_start(covered);
  let right_from = if covered.0 < frame.width() {
    frame.left + start.0
  } else {
    frame.right
  };
  let bottom_from = if covered.1 < frame.height() {
    frame.top + start.1
  } else {
    frame.bottom
  };

  let strip = |rect: Rect| {
    (rect.width() > 0 && rect.height() > 0)
      .then(|| rect.intersection(clip))
      .flatten()
      .map(|shown| shifted(&shown, origin))
  };

  [
    strip(Rect::from_ltrb(
      right_from,
      frame.top,
      frame.right,
      frame.bottom,
    )),
    strip(Rect::from_ltrb(
      frame.left,
      bottom_from,
      if is_even { right_from } else { frame.right },
      frame.bottom,
    )),
  ]
}

/// How much `frame` is stretched from `rest` along each axis.
#[allow(clippy::cast_precision_loss)]
fn frame_scale(rest: &Rect, frame: &Rect) -> (f32, f32) {
  let scale = |to: i32, from: i32| {
    if from > 0 {
      to as f32 / from as f32
    } else {
      1.0
    }
  };

  (
    scale(frame.width(), rest.width()),
    scale(frame.height(), rest.height()),
  )
}

/// `rect`, which goes with a window resting at `window_rest`, moved and
/// stretched along with that window to `frame`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub(crate) fn map_rect(
  rect: &Rect,
  window_rest: &Rect,
  frame: &Rect,
) -> Rect {
  let (scale_x, scale_y) = frame_scale(window_rest, frame);
  let x = |x: i32| {
    frame.left + ((x - window_rest.left) as f32 * scale_x).round() as i32
  };
  let y = |y: i32| {
    frame.top + ((y - window_rest.top) as f32 * scale_y).round() as i32
  };

  Rect::from_ltrb(x(rect.left), y(rect.top), x(rect.right), y(rect.bottom))
}

/// `rect` in the coordinates of a window whose top-left is at `origin`.
fn shifted(rect: &Rect, origin: (i32, i32)) -> RECT {
  RECT {
    left: rect.left - origin.0,
    top: rect.top - origin.1,
    right: rect.right - origin.0,
    bottom: rect.bottom - origin.1,
  }
}

#[cfg(test)]
mod tests {
  use super::{
    bar_rects, copy_rects, crop_fade, crop_rects, crop_weights,
    fill_strips, keeps_backdrop, keeps_ring, map_rect, ring_part_rects,
    same_set, scale_alpha, vignette_strength, BackdropOverlayParams, Band,
    Cut, Rect, RingPart, RECT,
  };
  use crate::{corner_bands::band_count, Color};

  /// Uncut, a bar is drawn whole and 1:1; cut, from its window's top-left,
  /// which holds only the part inside the clip.
  #[test]
  fn a_bar_copy_draws_its_window_one_to_one() {
    let clip = Rect::from_ltrb(0, 0, 1920, 1080);
    let bar = Rect::from_ltrb(100, 50, 500, 86);
    let (source, dest) = bar_rects(&bar, &clip, (0, 0)).unwrap();
    assert_eq!(ltrb(source), (0, 0, 400, 36));
    assert_eq!(ltrb(dest), (100, 50, 500, 86));

    let cut = Rect::from_ltrb(-100, 50, 300, 86);
    let (source, dest) = bar_rects(&cut, &clip, (0, 0)).unwrap();
    assert_eq!(ltrb(source), (0, 0, 300, 36));
    assert_eq!(ltrb(dest), (0, 50, 300, 86));

    let elsewhere = Rect::from_ltrb(1920, 0, 3840, 1080);
    assert!(bar_rects(&bar, &elsewhere, (1920, 0)).is_none());
  }

  fn backdrop(blur_amount: f32) -> BackdropOverlayParams {
    BackdropOverlayParams {
      tint: Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0x30,
      },
      blur_amount,
      corner_radius: 0.0,
      opacity: 1.0,
      saturation: 1.0,
      exposure: 0.0,
      contrast: 0.0,
      highlights: 0.0,
      shadows: 0.0,
      vignette: 0.0,
      grain: 0.0,
      parallax: 1.0,
    }
  }

  /// A kept ring copy draws the same overlay cut the same way; its width
  /// and corners come from its rects, set anew.
  #[test]
  fn a_kept_ring_needs_the_same_overlay_and_cut() {
    let cells = RingPart::all(Some(16));
    let whole = RingPart::all(None);

    assert!(keeps_ring(7, 7, &cells, Some(16)));
    assert!(keeps_ring(7, 7, &cells, Some(24)));
    assert!(keeps_ring(7, 7, &whole, None));
    assert!(!keeps_ring(7, 8, &cells, Some(16)));
    assert!(!keeps_ring(7, 7, &cells, None));
    assert!(!keeps_ring(7, 7, &whole, Some(16)));
  }

  /// A kept backdrop copy draws the same styles, in any order, cut from
  /// the same monitor.
  #[test]
  fn a_kept_backdrop_needs_the_same_styles_and_monitor() {
    let (focused, unfocused) = (backdrop(30.0), backdrop(10.0));
    let other = Rect::from_xy(1920, 0, 1920, 1080);

    assert!(keeps_backdrop(
      &[focused, unfocused],
      [&MONITOR, &MONITOR],
      &[unfocused, focused],
      &MONITOR,
    ));
    assert!(!keeps_backdrop(
      &[focused],
      [&MONITOR],
      &[unfocused],
      &MONITOR
    ));
    assert!(!keeps_backdrop(&[focused], [&MONITOR], &[], &MONITOR));
    assert!(!keeps_backdrop(&[focused], [&other], &[focused], &MONITOR));
  }

  const MONITOR: Rect = Rect {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
  };

  /// `(left, top, right, bottom)` of a `RECT`.
  type Edges = (i32, i32, i32, i32);

  fn ltrb(rect: RECT) -> Edges {
    (rect.left, rect.top, rect.right, rect.bottom)
  }

  /// `(rcSource, rcDestination)` of a 3 px ring around a window resting at
  /// (100, 100, 800x600), with the window at `frame`.
  fn ring_at(frame: &Rect) -> Option<(Edges, Edges)> {
    let window = Rect::from_xy(100, 100, 800, 600);

    copy_rects(&window.inset(-3), &window, frame, &MONITOR, (0, 0))
      .map(|(src, dst)| (ltrb(src), ltrb(dst)))
  }

  #[test]
  fn copy_moves_whole_with_its_window() {
    assert_eq!(
      ring_at(&Rect::from_xy(400, 100, 800, 600)),
      Some(((0, 0, 806, 606), (397, 97, 1203, 703)))
    );
  }

  #[test]
  fn copy_is_cut_at_the_clip() {
    assert_eq!(
      ring_at(&Rect::from_xy(1500, 100, 800, 600)),
      Some(((0, 0, 423, 606), (1497, 97, 1920, 703)))
    );
  }

  #[test]
  fn copy_scales_with_its_window() {
    assert_eq!(
      ring_at(&Rect::from_xy(200, 200, 400, 300)),
      Some(((0, 0, 806, 606), (198, 198, 602, 502)))
    );
  }

  #[test]
  fn copy_stretches_with_a_window_resized_on_one_axis() {
    assert_eq!(
      ring_at(&Rect::from_xy(100, 100, 400, 600)),
      Some(((0, 0, 806, 606), (98, 97, 502, 703)))
    );
  }

  /// `(rcSource, rcDestination)` of a backdrop cut from a monitor at
  /// (0, 0) for a window whose frame rests at (100, 100, 800x600) inside a
  /// rect 7 px wider on each side, with that rect moved to `rect`.
  fn crop_at(rect: &Rect) -> Option<(Edges, Edges)> {
    let window = Rect::from_xy(93, 100, 814, 607);
    let frame = Rect::from_xy(100, 100, 800, 600);

    let frame = map_rect(&frame, &window, rect);
    frame.intersection(&MONITOR).and_then(|shown| {
      crop_rects(&shown, &frame, &MONITOR, 1.0, (0, 0))
        .map(|(src, dst)| (ltrb(src), ltrb(dst)))
    })
  }

  /// `(rcSource, rcDestination)` of a backdrop with `parallax` for a frame
  /// at `frame`, shown where it is inside a monitor at (1920, 0), drawn
  /// into a surrogate spanning that monitor.
  fn parallax_crop_at(
    frame: &Rect,
    parallax: f32,
  ) -> Option<(Edges, Edges)> {
    let monitor = Rect::from_xy(1920, 0, 1920, 1080);
    frame.intersection(&monitor).and_then(|shown| {
      crop_rects(&shown, frame, &monitor, parallax, (1920, 0))
        .map(|(src, dst)| (ltrb(src), ltrb(dst)))
    })
  }

  /// The image trails the window: the frame's top-left is cut at its
  /// offset within the monitor times the parallax, rounded.
  #[test]
  fn parallax_cuts_the_backdrop_nearer_the_monitors_origin() {
    let frame = Rect::from_xy(2120, 101, 800, 600);
    assert_eq!(
      parallax_crop_at(&frame, 0.5),
      Some(((100, 51, 900, 651), (200, 101, 1000, 701)))
    );
    assert_eq!(
      parallax_crop_at(&frame, 1.0),
      Some(((200, 101, 1000, 701), (200, 101, 1000, 701)))
    );
  }

  /// Past the image, as a frame running off the monitor's left edge with
  /// parallax brings its right edge, nothing is drawn, as by the overlay.
  #[test]
  fn parallax_crop_leaves_out_what_is_past_the_image() {
    let frame = Rect::from_xy(1720, 0, 2120, 1080);
    // Cut from -100: what shows from x = 1920 on is the image from 100
    // on, which runs out 100 px before the monitor's right edge.
    assert_eq!(
      parallax_crop_at(&frame, 0.5),
      Some(((100, 0, 1920, 1080), (0, 0, 1820, 1080)))
    );
  }

  /// Above full parallax the image leads the window, and runs out past
  /// the frame's far edge.
  #[test]
  fn parallax_above_one_runs_out_past_the_far_edge() {
    let frame = Rect::from_xy(2520, 0, 800, 100);
    // Cut from 1200: the image runs out 80 px before the frame's right.
    assert_eq!(
      parallax_crop_at(&frame, 2.0),
      Some(((1200, 0, 1920, 100), (600, 0, 1320, 100)))
    );
  }

  #[test]
  fn backdrop_shows_the_desktop_behind_its_window_as_it_moves() {
    assert_eq!(
      crop_at(&Rect::from_xy(393, 100, 814, 607)),
      Some(((400, 100, 1200, 700), (400, 100, 1200, 700)))
    );
  }

  #[test]
  fn backdrop_is_cut_at_the_clip() {
    assert_eq!(
      crop_at(&Rect::from_xy(1493, 100, 814, 607)),
      Some(((1500, 100, 1920, 700), (1500, 100, 1920, 700)))
    );
  }

  #[test]
  fn copy_off_the_clip_is_not_drawn() {
    assert_eq!(ring_at(&Rect::from_xy(2000, 100, 800, 600)), None);
  }

  #[test]
  fn only_rounded_corners_in_rows_are_cut() {
    let square = backdrop(20.0);
    let rounded = BackdropOverlayParams {
      corner_radius: 8.0,
      ..square
    };

    assert_eq!(Cut::of(&square, Some(2.0)), Cut::Whole);
    assert_eq!(
      Cut::of(&rounded, Some(2.0)),
      Cut::Rows(band_count(8.0, Some(2.0)))
    );
    assert_eq!(Cut::Whole.thumbnails(), 1);
    assert_eq!(Cut::Rows(3).thumbnails(), 7);
  }

  /// Whole, a crop is the window's frame; in rows, they are cut for its
  /// corners as the window is scaled.
  #[test]
  fn crop_rows_scale_their_corners_with_the_window() {
    let frame = Rect::from_ltrb(0, 0, 200, 100);
    assert_eq!(
      Cut::Whole.rows(&frame, 8.0, (2.0, 2.0)),
      [Some(frame.clone())]
    );

    // 16 px across, 4 px down.
    let rows = Cut::Rows(2).rows(&frame, 8.0, (2.0, 0.5));
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], Some(Rect::from_ltrb(4, 0, 196, 1)));
    assert_eq!(rows[2], Some(Rect::from_ltrb(0, 4, 200, 96)));
  }

  #[test]
  fn same_set_ignores_order_and_repeats() {
    assert!(same_set(&[1, 2], &[2, 1, 2]));
    assert!(!same_set(&[1, 2], &[1]));
    assert!(!same_set(&[1], &[1, 3]));
    assert!(same_set::<i32>(&[], &[]));
  }

  /// A full-strength vignette's copy drawn at the strength of a style
  /// darkens as that style's own vignette does.
  #[test]
  fn vignette_copy_opacity_carries_the_style_strength() {
    let params = BackdropOverlayParams {
      tint: Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0x30,
      },
      blur_amount: 30.0,
      corner_radius: 0.0,
      opacity: 1.0,
      saturation: 1.0,
      exposure: 0.0,
      contrast: 0.0,
      highlights: 0.0,
      shadows: 0.0,
      vignette: 0.2,
      grain: 0.0,
      parallax: 1.0,
    };
    assert_eq!(scale_alpha(u8::MAX, vignette_strength(&params)), 51);

    let faded = BackdropOverlayParams {
      opacity: 0.5,
      vignette: 0.4,
      ..params
    };
    assert_eq!(scale_alpha(u8::MAX, vignette_strength(&faded)), 51);
    assert_eq!(scale_alpha(128, vignette_strength(&faded)), 26);
  }

  #[test]
  fn settled_style_draws_alone() {
    assert_eq!(crop_weights(2, Some(1), Some(1), 1.0), vec![0.0, 1.0]);
    assert_eq!(crop_weights(2, None, None, 1.0), vec![0.0, 0.0]);
  }

  #[test]
  fn crossfade_keeps_the_lower_crop_whole() {
    // Fading up to the upper crop draws it over the whole lower one.
    assert_eq!(crop_weights(2, Some(0), Some(1), 0.25), vec![1.0, 0.25]);
    // Fading down to the lower one fades the upper one out over it.
    assert_eq!(crop_weights(2, Some(1), Some(0), 0.25), vec![1.0, 0.75]);
  }

  #[test]
  fn fade_within_one_crop_draws_it_whole() {
    assert_eq!(crop_fade(Some(0), Some(0), 0.0), (Some(0), Some(0), 1.0));
    assert_eq!(crop_fade(None, None, 0.5), (None, None, 1.0));
  }

  #[test]
  fn fade_between_crops_runs_until_done() {
    assert_eq!(
      crop_fade(Some(0), Some(1), 0.25),
      (Some(0), Some(1), 0.25)
    );
    assert_eq!(crop_fade(Some(0), None, -0.1), (Some(0), None, 0.0));
    assert_eq!(crop_fade(Some(0), Some(1), 1.2), (Some(1), Some(1), 1.0));
  }

  #[test]
  fn crossfade_with_one_side_not_carried_fades_alone() {
    assert_eq!(crop_weights(2, None, Some(1), 0.25), vec![0.0, 0.25]);
    assert_eq!(crop_weights(2, Some(0), None, 0.25), vec![0.75, 0.0]);
  }

  /// A window resting at (100, 100, 800x600) with a 10 px ring around it,
  /// its corners reaching 16 px in.
  const RING_WINDOW: Rect = Rect {
    left: 100,
    top: 100,
    right: 900,
    bottom: 700,
  };
  const RING: Rect = Rect {
    left: 90,
    top: 90,
    right: 910,
    bottom: 710,
  };
  const CORNER_REACH: i32 = 16;

  /// `(rcSource, rcDestination)` of each of the ring's cells, with its
  /// window at `frame`, cut at `clip`.
  fn cells_at(frame: &Rect, clip: &Rect) -> Vec<Option<(Edges, Edges)>> {
    RingPart::all(Some(CORNER_REACH))
      .into_iter()
      .map(|part| {
        ring_part_rects(
          part,
          &RING,
          &RING_WINDOW,
          frame,
          clip,
          (0, 0),
          CORNER_REACH,
        )
        .map(|(src, dst)| (ltrb(src), ltrb(dst)))
      })
      .collect()
  }

  fn area((left, top, right, bottom): Edges) -> i32 {
    (right - left) * (bottom - top)
  }

  #[test]
  fn a_ring_is_cut_into_eight_cells_around_its_middle() {
    let parts = RingPart::all(Some(CORNER_REACH));

    assert_eq!(parts.len(), 8);
    assert!(!parts.contains(&RingPart::Cell(Band::Middle, Band::Middle)));
    assert_eq!(RingPart::all(None), vec![RingPart::Whole]);
  }

  /// At rest, the cells draw the ring 1:1 and cover all of it but its
  /// middle, each pixel once.
  #[test]
  fn ring_cells_at_rest_tile_the_ring() {
    let cells = cells_at(&RING_WINDOW, &MONITOR)
      .into_iter()
      .map(|cell| cell.expect("shown"))
      .collect::<Vec<_>>();

    for (src, dst) in &cells {
      assert_eq!(
        (src.0 + RING.left, src.1 + RING.top),
        (dst.0, dst.1),
        "drawn where it rests"
      );
      assert_eq!(area(*src), area(*dst), "drawn 1:1");
    }

    let middle = RING.inset(CORNER_REACH);
    let covered = cells.iter().map(|(_, dst)| area(*dst)).sum::<i32>();
    assert_eq!(
      covered,
      RING.width() * RING.height() - middle.width() * middle.height()
    );
  }

  /// Resized, the ring keeps its corners 1:1 at the window's new corners
  /// and stretches its edges to meet them.
  #[test]
  fn ring_cells_keep_their_corners_as_the_window_is_resized() {
    let frame = Rect::from_xy(100, 100, 1200, 300);
    let cells = cells_at(&frame, &MONITOR);
    let parts = RingPart::all(Some(CORNER_REACH));
    let cell = |column, row| {
      let index = parts
        .iter()
        .position(|part| *part == RingPart::Cell(column, row))
        .expect("a cell");
      cells[index].expect("shown")
    };

    assert_eq!(
      cell(Band::Start, Band::Start),
      ((0, 0, 16, 16), (90, 90, 106, 106))
    );
    assert_eq!(
      cell(Band::End, Band::End),
      ((804, 604, 820, 620), (1294, 394, 1310, 410))
    );
    // The top edge, stretched from 788 to 1188 px between its corners.
    assert_eq!(
      cell(Band::Middle, Band::Start),
      ((16, 0, 804, 16), (106, 90, 1294, 106))
    );
    // The left edge, squeezed from 588 to 288 px.
    assert_eq!(
      cell(Band::Start, Band::Middle),
      ((0, 16, 16, 604), (90, 106, 106, 394))
    );
  }

  /// Cut at the clip, a cell partly past it is cut with its source, and
  /// one wholly past it is not drawn.
  #[test]
  fn ring_cells_are_cut_at_the_clip() {
    let clip = Rect::from_ltrb(0, 0, 500, 1080);
    let cells = cells_at(&RING_WINDOW, &clip);
    let parts = RingPart::all(Some(CORNER_REACH));
    let cell = |column, row| {
      let index = parts
        .iter()
        .position(|part| *part == RingPart::Cell(column, row))
        .expect("a cell");
      cells[index]
    };

    assert_eq!(
      cell(Band::Middle, Band::Start),
      Some(((16, 0, 410, 16), (106, 90, 500, 106)))
    );
    assert_eq!(cell(Band::End, Band::Start), None);
  }

  /// A ring drawn smaller than its two corners has them cut to half its
  /// size, with no edge between them.
  #[test]
  fn ring_cells_of_a_tiny_ring_meet_in_its_middle() {
    let frame = Rect::from_xy(100, 100, 10, 600);
    let cells = cells_at(&frame, &MONITOR);
    let parts = RingPart::all(Some(CORNER_REACH));
    let cell = |column, row| {
      let index = parts
        .iter()
        .position(|part| *part == RingPart::Cell(column, row))
        .expect("a cell");
      cells[index]
    };

    // 30 px across: corners of 15.
    assert_eq!(
      cell(Band::Start, Band::Start),
      Some(((0, 0, 15, 16), (90, 90, 105, 106)))
    );
    assert_eq!(cell(Band::Middle, Band::Start), None);
    assert_eq!(
      cell(Band::End, Band::Start),
      Some(((805, 0, 820, 16), (105, 90, 120, 106)))
    );
  }

  /// Whole, a ring scales with its window, as any copy does.
  #[test]
  fn a_whole_ring_scales_with_its_window() {
    let frame = Rect::from_xy(200, 200, 400, 300);

    assert_eq!(
      ring_part_rects(
        RingPart::Whole,
        &RING,
        &RING_WINDOW,
        &frame,
        &MONITOR,
        (0, 0),
        CORNER_REACH,
      ),
      copy_rects(&RING, &RING_WINDOW, &frame, &MONITOR, (0, 0))
    );
  }

  /// `rcDestination`s of the fill around content covering `covered` of a
  /// frame at (100, 100, 800x600), cut at `clip`.
  fn strips(covered: (i32, i32), clip: &Rect) -> [Option<Edges>; 2] {
    let frame = Rect::from_xy(100, 100, 800, 600);
    fill_strips(&frame, covered, true, clip, (0, 0))
      .map(|strip| strip.map(ltrb))
  }

  #[test]
  fn no_fill_where_the_content_covers_the_frame() {
    assert_eq!(strips((800, 600), &MONITOR), [None, None]);
    assert_eq!(strips((900, 700), &MONITOR), [None, None]);
  }

  /// Short on both axes, the fill is an L of two strips that meet without
  /// overlapping, each reaching 2 px under the content's trailing edge.
  #[test]
  fn fill_is_an_l_under_the_contents_trailing_edges() {
    assert_eq!(
      strips((600, 500), &MONITOR),
      [Some((698, 100, 900, 700)), Some((100, 598, 698, 700))]
    );
  }

  /// One strip fading in as the other fades out, both cover the corner,
  /// so it is never without either.
  #[test]
  fn a_fill_at_two_opacities_covers_the_corner_twice() {
    let frame = Rect::from_xy(100, 100, 800, 600);
    let strips = fill_strips(&frame, (600, 500), false, &MONITOR, (0, 0));

    assert_eq!(
      strips.map(|strip| strip.map(ltrb)),
      [Some((698, 100, 900, 700)), Some((100, 598, 900, 700))]
    );
  }

  /// Short on one axis only, one strip spans the frame.
  #[test]
  fn fill_on_one_axis_spans_the_frame() {
    assert_eq!(
      strips((600, 600), &MONITOR),
      [Some((698, 100, 900, 700)), None]
    );
    assert_eq!(
      strips((800, 500), &MONITOR),
      [None, Some((100, 598, 900, 700))]
    );
  }

  #[test]
  fn fill_is_cut_at_the_clip() {
    let clip = Rect::from_ltrb(0, 0, 800, 1080);
    assert_eq!(
      strips((600, 500), &clip),
      [Some((698, 100, 800, 700)), Some((100, 598, 698, 700))]
    );

    let clip = Rect::from_ltrb(0, 0, 650, 1080);
    assert_eq!(
      strips((600, 500), &clip),
      [None, Some((100, 598, 650, 700))]
    );
  }
}
