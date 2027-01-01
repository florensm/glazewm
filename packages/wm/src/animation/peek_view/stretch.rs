//! Windows drawn scaled on their peeks as their size changes, their apps
//! resized behind them.

use std::{
  sync::Arc,
  time::{Duration, Instant},
};

use wm_platform::{EdgeColors, FillEdge, FillPlace, Rect, StillPlace};

use super::PeekResize;
use crate::{traits::WindowGetters, wm_state::WmState};

/// How long a stretched window takes at least to ease back to the scale
/// of its rect over its target once it has grown (see [`Stretch`]): a few
/// frames, short of `window_resize`'s 150 ms.
const STRETCH_SETTLE: Duration = Duration::from_millis(80);

/// How long after a window's rect changed size its app is given to paint
/// at that size.
///
/// The OS changes the rect before the app has even handled the resize, and
/// reports nothing once it has painted. Until then what the resize
/// uncovered is see-through: drawn or handed back at once, the wallpaper
/// flashed there.
const PAINT_GRACE: Duration = Duration::from_millis(50);

/// How long the fill, and a picture of the window as it was, take to fade
/// out over its new content.
const FILL_FADE: Duration = Duration::from_millis(100);

/// What is left of a shrinking window's way to its new size as the fill
/// begins to fade in over what it is about to lose, and as it covers that
/// whole, from when its app can be resized unseen.
///
/// An easing that starts fast gets there early, which leaves the app most
/// of the motion to paint at its new size. Not before a held resize key
/// repeats (every 33 ms), each of which would have the fill begin anew.
const CUT_FILL_WAY: (f32, f32) = (0.4, 0.15);

/// How long an app sent its new size under a picture of its window as it
/// was has to change size before that fades out all the same: it may
/// refuse the size, or hang.
const STILL_WAIT: Duration = Duration::from_millis(200);

/// Whether a window going from `from` to `target`, drawn filled, is sent
/// its new size as its motion starts: only one growing on both axes,
/// whose new content then arrives under the cut. One that shrinks on
/// either axis keeps its size, cut at its tile, until the fill covers all
/// it is to lose (see [`Stretch::is_cut_filled`]), so its content never
/// falls short of the drawn frame. One that also grows on the other is
/// grown there as its motion starts (see `platform_sync`'s
/// `grow_deferred`).
pub(super) fn resizes_at_start(from: &Rect, target: &Rect) -> bool {
  target.width() >= from.width() && target.height() >= from.height()
}

/// The sizes a window was read at, which tell how much of it its app has
/// had the time to paint (see [`PAINT_GRACE`]).
#[derive(Clone, Debug)]
struct SizeReads {
  /// Each size with when it was first read, `None` for the one it had to
  /// begin with, which it is painted at. Oldest first, never empty.
  sizes: Vec<(Option<Instant>, (i32, i32))>,
}

impl SizeReads {
  fn new(size: (i32, i32)) -> Self {
    Self {
      sizes: vec![(None, size)],
    }
  }

  /// Notes that the window was `size` at `now`, forgetting the sizes too
  /// old to matter.
  fn note(&mut self, size: (i32, i32), now: Instant) {
    if self.last().1 != size {
      self.sizes.push((Some(now), size));
    }
    let current = self.first_counted(now);
    self.sizes.drain(..current);
  }

  /// The last size read, with when it first was.
  fn last(&self) -> (Option<Instant>, (i32, i32)) {
    self.sizes[self.sizes.len() - 1]
  }

  /// The first size the window had less than [`PAINT_GRACE`] before `now`.
  fn first_counted(&self, now: Instant) -> usize {
    self
      .sizes
      .iter()
      .rposition(|(since, _)| has_painted_since(*since, now))
      .unwrap_or(0)
  }

  /// The size, per axis, the window is sure to be painted at by `now`: the
  /// smallest it had since [`PAINT_GRACE`] ago. One resized over and over
  /// thus follows its sizes that far behind.
  fn painted_at(&self, now: Instant) -> (i32, i32) {
    self.sizes[self.first_counted(now)..]
      .iter()
      .fold((i32::MAX, i32::MAX), |(width, height), (_, size)| {
        (width.min(size.0), height.min(size.1))
      })
  }

  /// Whether its app has had the time by `now` to paint it whole.
  fn is_painted(&self, now: Instant) -> bool {
    has_painted_since(self.last().0, now)
  }
}

/// Whether an app whose window changed size at `since`, if it did, has had
/// the time to paint it by `now`.
fn has_painted_since(since: Option<Instant>, now: Instant) -> bool {
  since.is_none_or(|since| {
    now.saturating_duration_since(since) >= PAINT_GRACE
  })
}

/// The fill of a window along one axis, right of its content or under it.
#[derive(Clone, Copy, Debug, Default)]
struct AxisFill {
  /// The length of the window the fill was last drawn past, if it showed
  /// for the window falling short of its frame.
  gap: Option<i32>,
  /// The fill fading out, once the window has painted what it covers.
  fade: Option<FillFade>,
}

impl AxisFill {
  /// Has the fill fade out from `now` once the window is `painted` as
  /// long as its `target`, which the fill covered some of. Past that, as
  /// where an easing overshoots it, nothing painted is to show.
  fn note_painted(&mut self, painted: i32, target: i32, now: Instant) {
    if let Some(from) =
      self.gap.filter(|from| painted >= target && *from < target)
    {
      self.fade = Some(FillFade { since: now, from });
    }
  }

  /// Where the fill goes at `now` with `sampled` of the window, which has
  /// `drawable` to draw, drawn `drawn` long: past that, or fading out
  /// from where it last was over a window that covers it.
  fn place(
    &mut self,
    drawable: i32,
    sampled: i32,
    drawn: i32,
    now: Instant,
  ) -> FillEdge {
    let is_short = sampled < drawn;
    self.gap = is_short.then_some(drawable);

    self
      .fade
      .filter(|_| !is_short)
      .map(|fade| FillEdge {
        from: fade.from.min(sampled),
        opacity: fade.opacity_at(now),
      })
      .filter(|edge| edge.opacity > 0.0)
      .unwrap_or(FillEdge {
        from: sampled,
        opacity: 1.0,
      })
  }

  /// `edge`, just [placed](Self::place), or the fill at `opacity` over
  /// what the window loses past its `target`, unless it is short of its
  /// frame.
  fn cut_past(
    &self,
    edge: FillEdge,
    target: i32,
    opacity: f32,
  ) -> FillEdge {
    if opacity > 0.0 && target < edge.from && self.gap.is_none() {
      FillEdge {
        from: target,
        opacity,
      }
    } else {
      edge
    }
  }

  fn is_gone(&self, now: Instant) -> bool {
    self.fade.is_none_or(|fade| fade.opacity_at(now) <= 0.0)
  }
}

/// The fill of a window fading out over the content its app has painted
/// there.
#[derive(Clone, Copy, Debug)]
struct FillFade {
  since: Instant,
  /// The window's length the fill was drawn past as it began to.
  from: i32,
}

impl FillFade {
  /// The opacity of the fill at `now`, 0 once it is gone.
  fn opacity_at(&self, now: Instant) -> f32 {
    left_of(now.saturating_duration_since(self.since), FILL_FADE)
  }
}

/// A picture of a window as it was, drawn over it while its app is resized
/// (see [`PeekResize::Dissolve`]).
#[derive(Clone, Copy, Debug)]
struct Still {
  /// The window's size in it.
  size: (i32, i32),
  stage: StillStage,
}

#[derive(Clone, Copy, Debug)]
enum StillStage {
  /// Yet to be frozen: it shows what the window does.
  Live,
  /// Frozen, covering the window, which was sent its new size at the
  /// instant given, as large as given until then, if it was.
  Frozen(Option<(Instant, (i32, i32))>),
  /// Fading out since the instant given.
  Fading(Instant),
}

impl Still {
  /// Whether it hides all its window's app repaints.
  fn covers(&self) -> bool {
    !matches!(self.stage, StillStage::Fading(_))
  }

  /// The fraction of the window's opacity it is drawn at, at `now`.
  fn cover_at(&self, now: Instant) -> f32 {
    match self.stage {
      StillStage::Live | StillStage::Frozen(_) => 1.0,
      StillStage::Fading(since) => {
        left_of(now.saturating_duration_since(since), FILL_FADE)
      }
    }
  }

  /// Has it fade out from `now` once the window, as `reads` say, changed
  /// size since it was sent its new one and had the time to paint, or
  /// [`STILL_WAIT`] is over.
  fn note_painted(&mut self, reads: &SizeReads, now: Instant) {
    let StillStage::Frozen(Some((sent_at, size))) = self.stage else {
      return;
    };

    // By size: when that was read isn't on the clock frames go by.
    let has_resized = reads.last().1 != size;
    let has_waited = now.saturating_duration_since(sent_at) >= STILL_WAIT;
    if (has_resized && reads.is_painted(now)) || has_waited {
      self.stage = StillStage::Fading(now);
    }
  }
}

/// A window drawn scaled as its size changes, its app resized behind its
/// cloak as the motion starts.
///
/// Its picture always covers its animated rect, sampled from no more of
/// the window than it is sure to have. Its scale is the rect over its
/// target, which ends 1:1 and doesn't change as the app's content
/// arrives, times a cover of 1 or more (see
/// `WindowPeek::place_stretched`): what it takes a window yet to grow to
/// reach across the rect. Once it has grown, the cover eases back to 1
/// rather than stepping, over what is left of the motion or
/// [`STRETCH_SETTLE`], whichever is longer (see [`Settle`]). Over a fixed
/// time alone, an app redrawn early zoomed out ahead of the motion, and
/// one redrawn late zoomed out after it had come to rest.
#[derive(Clone, Debug)]
pub(super) struct Stretch {
  /// The real window's rect, as last read (see
  /// [`note_actual`](Self::note_actual)).
  actual: Option<Rect>,
  /// The sizes it was read at, none until it could be read.
  reads: Option<SizeReads>,
  /// Whether the window was its target's size as last read, painted there
  /// or not.
  has_size: bool,
  /// Whether the window has been its target's size for long enough to be
  /// painted there (see [`PAINT_GRACE`]), after which it is sampled
  /// whole: before, no larger than the target, as a resize still on its
  /// way there may land before the frame is composited.
  pub(super) reached: bool,
  /// The cover it was last drawn with, per axis.
  pub(super) cover: (f32, f32),
  /// How its cover eases back to 1, once it began to.
  settle: Option<Settle>,
  /// How it is to be drawn: filled, or scaled per axis or evenly.
  resize: PeekResize,
  /// How it is drawn: as `resize` says, or scaled for one with no color
  /// to be filled with (see [`scale_if_colorless`]).
  ///
  /// [`scale_if_colorless`]: Self::scale_if_colorless
  drawn_as: PeekResize,
  /// Whether, filled, its window is yet to be sent its new size, once
  /// what it loses is covered or its motion is done (see
  /// [`resizes_at_start`]). Sampled as it is meanwhile.
  pub(super) deferred: bool,
  /// Its fill right of its content, and under it.
  right: AxisFill,
  bottom: AxisFill,
  /// The picture of the window as it was over the two, if one is drawn.
  still: Option<Still>,
  /// The window's edge colors, as last sampled, which it is filled with
  /// (see [`note_fill_inputs`]).
  pub(super) edge_colors: Option<Arc<EdgeColors>>,
  /// The smallest size, per axis, the window was sent by a grab and may
  /// not have reported yet (see `WindowPlacer::unlanded`).
  pub(super) in_flight: Option<(i32, i32)>,
}

/// A stretched window's cover easing back to 1 (see [`Stretch`]).
#[derive(Clone, Debug)]
struct Settle {
  /// When it began to.
  since: Instant,
  /// The cover it began from, per axis.
  from: (f32, f32),
  /// The size it was drawn at as it began to, and the target's, per
  /// axis: what is left of that way paces it. `None` for one retargeted,
  /// which eases over [`STRETCH_SETTLE`] alone.
  span: Option<((i32, i32), (i32, i32))>,
}

impl Settle {
  /// The cover, per axis, at `now` with the window drawn at `rect`.
  fn cover_at(&self, now: Instant, rect: &Rect) -> (f32, f32) {
    let time = time_left(now.saturating_duration_since(self.since));
    let way = self.span.map_or((0.0, 0.0), |(start, target)| {
      (
        way_left(start.0, target.0, rect.width()),
        way_left(start.1, target.1, rect.height()),
      )
    });

    (
      1.0 + (self.from.0 - 1.0) * time.max(way.0),
      1.0 + (self.from.1 - 1.0) * time.max(way.1),
    )
  }
}

impl Stretch {
  /// One for a window whose rect is `actual`, if it could be read, drawn
  /// as `resize` says, its new size not sent as its motion starts if
  /// `deferred`.
  pub(super) fn at(
    actual: Option<Rect>,
    resize: PeekResize,
    deferred: bool,
  ) -> Self {
    Self {
      reads: actual
        .as_ref()
        .map(|actual| SizeReads::new(size_of(actual))),
      actual,
      has_size: false,
      reached: false,
      cover: (1.0, 1.0),
      settle: None,
      resize,
      drawn_as: resize,
      deferred: resize.is_filled() && deferred,
      right: AxisFill::default(),
      bottom: AxisFill::default(),
      still: None,
      edge_colors: None,
      in_flight: None,
    }
  }

  pub(super) fn resize(&self) -> PeekResize {
    self.resize
  }

  /// Whether it is drawn filled rather than scaled (see [`PeekResize`]).
  pub(super) fn is_filled(&self) -> bool {
    self.drawn_as.is_filled()
  }

  /// Draws a picture of the window over it from now on, which shows what
  /// it does until it is [frozen](Self::note_frozen). Until then its new
  /// size isn't sent. Not for a window that couldn't be read.
  pub(super) fn cover_with_still(&mut self) {
    self.still = self.actual.as_ref().map(|actual| Still {
      size: size_of(actual),
      stage: StillStage::Live,
    });
    self.deferred |= self.still.is_some();
  }

  /// Draws the window without a picture of it from now on, its new size
  /// not sent at once if `deferred`.
  pub(super) fn forgo_still(&mut self, deferred: bool) {
    if self.still.take().is_some() {
      self.deferred = deferred;
    }
  }

  /// Notes that its picture of the window is no longer drawn. A new size
  /// kept from the window until it was frozen is then sent as
  /// [`takes_size`](Self::takes_size) says.
  pub(super) fn note_still_lost(&mut self) {
    self.still = None;
  }

  pub(super) fn has_still(&self) -> bool {
    self.still.is_some()
  }

  /// Whether a picture of the window hides all its app repaints.
  pub(super) fn is_covered(&self) -> bool {
    self.still.as_ref().is_some_and(Still::covers)
  }

  /// Whether its picture of the window is yet to be frozen.
  pub(super) fn has_live_still(&self) -> bool {
    self
      .still
      .as_ref()
      .is_some_and(|still| matches!(still.stage, StillStage::Live))
  }

  /// Notes that its picture of the window was frozen, which has to be
  /// composited before the window is sent its new size.
  pub(super) fn note_frozen(&mut self) {
    if let Some(still) = &mut self.still {
      still.stage = StillStage::Frozen(None);
    }
  }

  /// Where its picture of the window goes at `now`, if one is drawn.
  pub(super) fn place_still(&self, now: Instant) -> Option<StillPlace> {
    self.still.as_ref().map(|still| StillPlace {
      size: still.size,
      cover: still.cover_at(now),
    })
  }

  /// Whether, scaled, it is scaled evenly on both axes.
  pub(super) fn is_uniform(&self) -> bool {
    self.drawn_as == PeekResize::Zoom
  }

  /// Notes the real window's rect `actual`, read at `now`.
  pub(super) fn note_actual(&mut self, actual: Rect, now: Instant) {
    let size = size_of(&actual);
    match &mut self.reads {
      Some(reads) => reads.note(size, now),
      None => self.reads = Some(SizeReads::new(size)),
    }
    self.actual = Some(actual);
  }

  /// The part of the real window to draw at `now`: what is sure to be
  /// painted, or all of it if a grab resizes it live (`is_grabbed`), which
  /// is to follow the mouse. `None` if it couldn't be read.
  pub(super) fn drawable(
    &self,
    now: Instant,
    is_grabbed: bool,
  ) -> Option<Rect> {
    let actual = self.actual.as_ref()?;
    if is_grabbed {
      return Some(actual.clone());
    }

    let (width, height) = self.reads.as_ref()?.painted_at(now);
    Some(Rect::from_xy(actual.x(), actual.y(), width, height))
  }

  /// Whether the real window isn't `target`'s size, as last read, though
  /// filled at it: its frame is yet to become the one drawn.
  pub(super) fn is_short_of(&self, target: &Rect) -> bool {
    self.is_filled()
      && self
        .actual
        .as_ref()
        .is_some_and(|actual| !is_same_size(actual, target))
  }

  /// Notes at `now`, drawn at `rect`, whether the window has reached the
  /// size of `target`, from when its cover settles. Its fill, unless
  /// `is_grabbed`, fades out from when it has painted all `target` shows
  /// of it, though it may be larger until its motion is done; so does a
  /// picture of it as it was (see [`Still::note_painted`]).
  pub(super) fn note_target(
    &mut self,
    target: &Rect,
    rect: &Rect,
    now: Instant,
    is_grabbed: bool,
  ) {
    self.has_size = self
      .actual
      .as_ref()
      .is_some_and(|actual| is_same_size(actual, target));
    let is_painted = self
      .reads
      .as_ref()
      .is_some_and(|reads| reads.is_painted(now));

    if let Some(reads) = self.reads.as_ref().filter(|_| !is_grabbed) {
      let (width, height) = reads.painted_at(now);
      self.right.note_painted(width, target.width(), now);
      self.bottom.note_painted(height, target.height(), now);
    }

    if let Some((still, reads)) =
      self.still.as_mut().zip(self.reads.as_ref())
    {
      still.note_painted(reads, now);
    }
    if self.still.is_some_and(|still| still.cover_at(now) <= 0.0) {
      self.still = None;
    }

    if !self.reached && self.has_size && is_painted {
      self.reached = true;
      self.settle = Some(Settle {
        since: now,
        from: self.cover,
        span: Some((
          (rect.width(), rect.height()),
          (target.width(), target.height()),
        )),
      });
    }
  }

  /// Where the fill goes at `now` with `sampled` of the window, which has
  /// `drawable` to draw, drawn at `rect`: past that, fading out from where
  /// it last was over a window that covers `rect`, or fading in over what
  /// one yet to be sent its size loses past `target`, `way_left` of its
  /// way there (see [`CUT_FILL_WAY`]).
  pub(super) fn place_fill(
    &mut self,
    drawable: &Rect,
    sampled: (i32, i32),
    rect: &Rect,
    target: &Rect,
    way_left: f32,
    now: Instant,
  ) -> FillPlace {
    let cut = self.cut_fill_opacity(way_left);
    let right =
      self
        .right
        .place(drawable.width(), sampled.0, rect.width(), now);
    let bottom =
      self
        .bottom
        .place(drawable.height(), sampled.1, rect.height(), now);

    FillPlace {
      right: self.right.cut_past(right, target.width(), cut),
      bottom: self.bottom.cut_past(bottom, target.height(), cut),
    }
  }

  /// The opacity of the fill over what a window yet to be sent its size
  /// loses, `way_left` of its way there: none for one without a color to
  /// fill with, or under a picture of it, which shows that as it was.
  fn cut_fill_opacity(&self, way_left: f32) -> f32 {
    if !self.deferred || self.edge_colors.is_none() || self.is_covered() {
      return 0.0;
    }

    let (begins, covers) = CUT_FILL_WAY;
    ((begins - way_left) / (begins - covers)).clamp(0.0, 1.0)
  }

  /// Whether a window kept from its new size, going from `start` to
  /// `target` with `way_left` of its way there, can be sent it before its
  /// motion is done, its app's repaint hidden: by a frozen picture of it,
  /// or by the fill over all it is to lose, if anything.
  pub(super) fn takes_size(
    &self,
    start: &Rect,
    target: &Rect,
    way_left: f32,
  ) -> bool {
    if self.is_covered() {
      !self.has_live_still()
    } else {
      resizes_at_start(start, target)
        || self.cut_fill_opacity(way_left) >= 1.0
    }
  }

  /// Draws a filled window growing to `target` scaled instead if it has no
  /// edge color to fill with, before its fill first shows: the wallpaper
  /// would there. One yet to be sent its size, larger than `target` on one
  /// axis, can't be.
  fn scale_if_colorless(&mut self, target: &Rect) {
    let grows = self.actual.as_ref().is_some_and(|actual| {
      actual.width() < target.width() || actual.height() < target.height()
    });
    if self.is_filled()
      && self.edge_colors.is_none()
      && grows
      && !self.deferred
      && self.still.is_none()
      && self.right.gap.is_none()
      && self.bottom.gap.is_none()
    {
      self.drawn_as = PeekResize::Stretch;
    }
  }

  /// Stops keeping its window from its new size at `now`, if it was.
  /// Returns whether it did: it is to be sent it now, and yet to reach it.
  /// A picture of it not frozen by then no longer covers that.
  pub(super) fn end_deferral(&mut self, now: Instant) -> bool {
    if !std::mem::take(&mut self.deferred) {
      return false;
    }

    let size = self.reads.as_ref().map(|reads| reads.last().1);
    self.still = self.still.take().and_then(|still| {
      let stage = match still.stage {
        StillStage::Live => return None,
        StillStage::Frozen(_) => {
          StillStage::Frozen(Some((now, size.unwrap_or(still.size))))
        }
        StillStage::Fading(_) => still.stage,
      };
      Some(Still { stage, ..still })
    });
    self.reached = false;
    true
  }

  /// Heads it for `target` instead of `from` at `now`: yet to reach it,
  /// its cover settling from what keeps the scale it was last drawn at.
  /// Its new size isn't sent as its motion starts if `deferred`, or while
  /// a picture of it covers it: then a tick later.
  #[allow(clippy::cast_precision_loss)]
  fn retarget(
    &mut self,
    from: &Rect,
    target: &Rect,
    deferred: bool,
    now: Instant,
  ) {
    // Sent a size it is yet to report, the window may still take it.
    if !self.deferred && !self.has_size {
      if let Some(reads) = &mut self.reads {
        let last = reads.last().1;
        reads.note(
          (last.0.min(from.width()), last.1.min(from.height())),
          now,
        );
      }
    }
    let is_covered = match &mut self.still {
      Some(Still {
        stage: StillStage::Frozen(sent),
        ..
      }) => {
        *sent = None;
        true
      }
      _ => self.has_live_still(),
    };
    self.deferred = self.is_filled() && (deferred || is_covered);
    self.has_size = false;

    let kept = |cover: f32, from: i32, to: i32| {
      if from > 0 {
        (cover * to as f32 / from as f32).max(1.0)
      } else {
        1.0
      }
    };
    let cover = self.cover;

    self.reached = false;
    self.settle = Some(Settle {
      since: now,
      from: (
        kept(cover.0, from.width(), target.width()),
        kept(cover.1, from.height(), target.height()),
      ),
      span: None,
    });
  }

  /// The least cover it is drawn with at `now`, drawn at `rect`.
  pub(super) fn cover_at(&self, now: Instant, rect: &Rect) -> (f32, f32) {
    self
      .settle
      .as_ref()
      .map_or((1.0, 1.0), |settle| settle.cover_at(now, rect))
  }

  /// Whether it has come to rest at `now`, drawn at `rect`, so it can
  /// land: painted at its target's size, with its scale back at 1:1, or
  /// its fill and any picture of it as it was gone. One whose size isn't
  /// sent before it lands, or that can't be read, isn't waited for, nor
  /// a scaled one short of its target.
  pub(super) fn is_settled(&self, now: Instant, rect: &Rect) -> bool {
    if self.deferred || self.actual.is_none() {
      return true;
    }
    if !self.reached {
      return !self.is_filled() && !self.has_size;
    }

    self.cover_at(now, rect) == (1.0, 1.0)
      && self.right.is_gone(now)
      && self.bottom.is_gone(now)
      && self.still.is_none_or(|still| still.cover_at(now) <= 0.0)
  }
}

/// What is left of a cover easing back to 1, `elapsed` after it began to,
/// by time alone.
fn time_left(elapsed: Duration) -> f32 {
  left_of(elapsed, STRETCH_SETTLE)
}

/// What is left of something easing out over `duration`, `elapsed` after
/// it began to: fast at first, 0 from `duration` on.
fn left_of(elapsed: Duration, duration: Duration) -> f32 {
  let left =
    1.0 - (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.0);

  left * left
}

fn size_of(rect: &Rect) -> (i32, i32) {
  (rect.width(), rect.height())
}

/// What is left of the way a window's size goes from `start` to `target`,
/// drawn at `rect`, on the axis with more of it left (see [`way_left`]).
pub(super) fn size_way_left(
  start: &Rect,
  target: &Rect,
  rect: &Rect,
) -> f32 {
  way_left(start.width(), target.width(), rect.width()).max(way_left(
    start.height(),
    target.height(),
    rect.height(),
  ))
}

/// What is left, along one axis, of the way from the length `start` to
/// `target`, drawn `drawn` long: 1 where it began, 0 once there (or past
/// it, overshooting). The motion's own easing then paces what goes by it,
/// e.g. a cover settling, so it ends with it.
#[allow(clippy::cast_precision_loss)]
fn way_left(start: i32, target: i32, drawn: i32) -> f32 {
  let way = target - start;
  if way == 0 {
    return 0.0;
  }

  ((target - drawn) as f32 / way as f32).clamp(0.0, 1.0)
}

/// The size of a window, drawn filled at `rect`, that is sure to be drawn
/// (see `WindowPeek::place_filled`): per axis, the smallest of what can be
/// drawn of it, `drawable` (see [`Stretch::drawable`]), the rect's, and
/// those of sizes it was sent and is yet to report, `in_flight`.
pub(super) fn sampled_size(
  drawable: &Rect,
  rect: &Rect,
  in_flight: impl IntoIterator<Item = (i32, i32)>,
) -> (i32, i32) {
  [size_of(drawable), size_of(rect)]
    .into_iter()
    .chain(in_flight)
    .fold((i32::MAX, i32::MAX), |(width, height), size| {
      (width.min(size.0), height.min(size.1))
    })
}

/// Notes on the peek of each window drawn filled its edge colors, as last
/// sampled, to fill with, and the sizes a grab sent it that it may not
/// have reported yet.
pub(in crate::animation) fn note_fill_inputs(state: &mut WmState) {
  let inputs = state
    .animation_manager
    .peeks
    .entries
    .iter()
    .filter(|(_, entry)| {
      entry.stretch.as_ref().is_some_and(|stretch| {
        stretch.is_filled() || entry.hold.is_by_grab()
      })
    })
    .filter_map(|(id, _)| {
      let native = state.window_by_id(*id)?.native().clone();
      let colors =
        state.animation_manager.cached_edge_colors(native.hwnd().0);
      Some((*id, colors, state.grab.unlanded(native.id())))
    })
    .collect::<Vec<_>>();

  for (id, colors, in_flight) in inputs {
    let Some(entry) = state.animation_manager.peeks.entries.get_mut(&id)
    else {
      continue;
    };
    let is_grabbed = entry.hold.is_by_grab();
    if let Some(stretch) = &mut entry.stretch {
      stretch.edge_colors = colors.or(stretch.edge_colors.take());
      stretch.in_flight = in_flight;
      if !is_grabbed {
        stretch.scale_if_colorless(&entry.motion.target_rect);
      }
    }
  }
}

/// Whether `a` and `b` are the same size.
pub(super) fn is_same_size(a: &Rect, b: &Rect) -> bool {
  a.width() == b.width() && a.height() == b.height()
}

/// The stretch an entry keeps as it is moved on at `now`, from heading
/// for `from` to `target`: none without a `resize`, else its own,
/// retargeted if its size changes (see [`Stretch::retarget`]), or a new
/// one for a window at `actual`. Its new size isn't sent as its motion
/// starts if `deferred`.
pub(super) fn restretched(
  stretch: Option<Stretch>,
  resize: Option<PeekResize>,
  deferred: bool,
  actual: impl FnOnce() -> Option<Rect>,
  from: &Rect,
  target: &Rect,
  now: Instant,
) -> Option<Stretch> {
  resize.map(|resize| match stretch {
    Some(mut kept) => {
      if !is_same_size(from, target) {
        kept.retarget(from, target, deferred, now);
      }
      kept
    }
    None => Stretch::at(actual(), resize, deferred),
  })
}

#[cfg(test)]
mod tests {
  use std::{
    sync::Arc,
    time::{Duration, Instant},
  };

  use wm_platform::{
    Color, EdgeColors, FillEdge, FillPlace, Rect, StillPlace,
  };

  use super::{
    resizes_at_start, restretched, sampled_size, size_way_left, time_left,
    way_left, SizeReads, Stretch, CUT_FILL_WAY, FILL_FADE, PAINT_GRACE,
    STILL_WAIT, STRETCH_SETTLE,
  };
  use crate::animation::peek_view::{tests::tile, PeekResize};

  /// By time, a cover eases back without a step: all there as it begins,
  /// most of the way early, none of it from the settle time on.
  #[test]
  fn a_cover_settles_to_one_without_a_step() {
    assert_eq!(time_left(Duration::ZERO), 1.0);
    let half = time_left(STRETCH_SETTLE / 2);
    assert!(half > 0.0 && half < 0.5, "{half}");
    assert_eq!(time_left(STRETCH_SETTLE), 0.0);
    assert_eq!(time_left(STRETCH_SETTLE * 3), 0.0);
  }

  /// By the way left to its target, growing or shrinking: all of it where
  /// it began, none once there or past it, and none on an axis that
  /// doesn't change.
  #[test]
  fn a_cover_settles_with_the_way_left() {
    assert_eq!(way_left(1000, 2000, 1000), 1.0);
    assert_eq!(way_left(1000, 2000, 1750), 0.25);
    assert_eq!(way_left(1000, 2000, 2000), 0.0);
    assert_eq!(way_left(1000, 2000, 2010), 0.0);
    assert_eq!(way_left(2000, 1000, 1500), 0.5);
    assert_eq!(way_left(600, 600, 600), 0.0);
  }

  /// Reached early, a cover settles with the motion rather than ahead of
  /// it, and is 1 as the window is drawn at its target.
  #[test]
  fn a_stretch_reached_early_settles_with_its_motion() {
    let t0 = Instant::now();
    let target = Rect::from_xy(0, 0, 2000, 600);
    let mut stretch = Stretch::at(
      Some(Rect::from_xy(0, 0, 2000, 600)),
      PeekResize::Stretch,
      false,
    );
    stretch.cover = (2.0, 1.0);
    let drawn = Rect::from_xy(0, 0, 1000, 600);
    stretch.note_target(&target, &drawn, t0, false);

    // Past the settle time, half the way left: half the cover left.
    let later = t0 + STRETCH_SETTLE * 2;
    let halfway = Rect::from_xy(0, 0, 1500, 600);
    assert_eq!(stretch.cover_at(later, &halfway), (1.5, 1.0));
    assert!(!stretch.is_settled(later, &halfway));
    assert_eq!(stretch.cover_at(later, &target), (1.0, 1.0));
    assert!(stretch.is_settled(later, &target));

    // Early on, by time where that is slower.
    assert_eq!(stretch.cover_at(t0, &target), (2.0, 1.0));
  }

  /// A window seen at its target's size settles from the cover it was
  /// last drawn with, and lands only once that is 1. One short of its
  /// target isn't waited for.
  #[test]
  fn a_stretch_settles_once_its_window_has_its_size() {
    let t0 = Instant::now();
    let target = Rect::from_xy(100, 50, 1200, 600);
    let mut stretch =
      Stretch::at(Some(tile()), PeekResize::Stretch, false);
    stretch.cover = (1.5, 1.0);

    stretch.note_target(&target, &target, t0, false);
    assert!(!stretch.reached && stretch.is_settled(t0, &target));
    assert_eq!(stretch.cover_at(t0, &target), (1.0, 1.0));

    // At its size wherever it is, it is waited for to paint at it.
    stretch.note_actual(Rect::from_xy(500, 50, 1200, 600), t0);
    stretch.note_target(&target, &target, t0, false);
    assert!(!stretch.reached && !stretch.is_settled(t0, &target));

    let painted = t0 + PAINT_GRACE;
    stretch.note_target(&target, &target, painted, false);
    assert!(stretch.reached);
    assert_eq!(stretch.cover_at(painted, &target), (1.5, 1.0));
    assert!(!stretch.is_settled(painted, &target));

    // Noted again later, it doesn't start over.
    let later = painted + STRETCH_SETTLE;
    stretch.note_target(&target, &target, later, false);
    assert_eq!(stretch.cover_at(later, &target), (1.0, 1.0));
    assert!(stretch.is_settled(later, &target));
  }

  /// A stretch keeps the style it was made in: zoomed is scaled evenly,
  /// never filled.
  #[test]
  fn a_stretch_keeps_its_style() {
    for resize in [PeekResize::Stretch, PeekResize::Zoom, PeekResize::Fill]
    {
      let stretch = Stretch::at(Some(tile()), resize, false);
      assert_eq!(stretch.resize(), resize);
      assert_eq!(stretch.is_uniform(), resize == PeekResize::Zoom);
      assert_eq!(stretch.is_filled(), resize == PeekResize::Fill);
    }
  }

  /// A stretch kept as its window moves on keeps its last read. Headed
  /// for another size, it is yet to reach it, and keeps its scale: its
  /// cover times the new target over the old, or 1 where that is less.
  #[test]
  fn a_kept_stretch_keeps_its_scale_for_a_new_size() {
    let t0 = Instant::now();
    let old = Rect::from_xy(100, 50, 1000, 600);
    let read = || {
      let mut stretch =
        Stretch::at(Some(old.clone()), PeekResize::Stretch, false);
      stretch.note_target(&old, &old, t0, false);
      stretch
    };
    let unread = || -> Option<Rect> { panic!("read again") };

    let moved = restretched(
      Some(read()),
      Some(PeekResize::Stretch),
      false,
      unread,
      &old,
      &Rect::from_xy(500, 50, 1000, 600),
      t0,
    );
    assert!(moved.is_some_and(|kept| kept.reached));

    let wider = Rect::from_xy(100, 50, 1200, 300);
    let resized = restretched(
      Some(read()),
      Some(PeekResize::Stretch),
      false,
      unread,
      &old,
      &wider,
      t0,
    );
    assert!(resized.is_some_and(|kept| {
      !kept.reached
        && kept.actual == Some(old.clone())
        && kept.cover_at(t0, &wider) == (1.2, 1.0)
    }));

    assert!(restretched(
      Some(read()),
      None,
      false,
      unread,
      &old,
      &wider,
      t0
    )
    .is_none());

    let fresh = restretched(
      None,
      Some(PeekResize::Fill),
      true,
      || Some(tile()),
      &old,
      &wider,
      t0,
    );
    assert!(fresh.is_some_and(|fresh| {
      fresh.actual == Some(tile())
        && !fresh.reached
        && fresh.is_filled()
        && fresh.deferred
        && fresh.cover_at(t0, &wider) == (1.0, 1.0)
    }));
  }

  /// Filled, a window growing on both axes is sent its size as it starts;
  /// one shrinking on either keeps its size until it lands.
  #[test]
  fn a_filled_window_is_resized_at_the_start_only_to_grow() {
    let from = Rect::from_xy(0, 0, 800, 600);

    assert!(resizes_at_start(&from, &Rect::from_xy(0, 0, 900, 600)));
    assert!(resizes_at_start(&from, &Rect::from_xy(50, 0, 900, 700)));
    assert!(!resizes_at_start(&from, &Rect::from_xy(0, 0, 700, 600)));
    assert!(!resizes_at_start(&from, &Rect::from_xy(0, 0, 900, 500)));
  }

  fn at_size(width: i32, height: i32) -> Rect {
    Rect::from_xy(0, 0, width, height)
  }

  fn grey() -> Arc<EdgeColors> {
    Arc::new(EdgeColors::flat(Color {
      r: 40,
      g: 40,
      b: 40,
      a: 255,
    }))
  }

  /// The fill drawn at full past `size`.
  fn past(size: (i32, i32)) -> FillPlace {
    FillPlace {
      right: FillEdge {
        from: size.0,
        opacity: 1.0,
      },
      bottom: FillEdge {
        from: size.1,
        opacity: 1.0,
      },
    }
  }

  /// A window is painted at a size only a while after it was first read at
  /// it, but at once at a smaller one, which leaves nothing uncovered.
  #[test]
  fn a_window_is_painted_a_while_after_it_grows() {
    let t0 = Instant::now();
    let mut reads = SizeReads::new((800, 600));
    assert_eq!(reads.painted_at(t0), (800, 600));
    assert!(reads.is_painted(t0));

    reads.note((1000, 500), t0);
    assert_eq!(reads.painted_at(t0), (800, 500));
    assert!(!reads.is_painted(t0));

    // Read the same meanwhile, it isn't put off.
    reads.note((1000, 500), t0 + PAINT_GRACE / 2);
    assert_eq!(reads.painted_at(t0 + PAINT_GRACE), (1000, 500));
    assert!(reads.is_painted(t0 + PAINT_GRACE));
  }

  /// Growing over and over, as with a resize key held, a window's painted
  /// size follows a while behind rather than waiting for it to stop.
  #[test]
  fn a_window_growing_on_is_painted_a_while_behind() {
    let t0 = Instant::now();
    let step = PAINT_GRACE / 2;
    let mut reads = SizeReads::new((100, 600));
    for i in 0..10 {
      reads.note((200 + i * 100, 600), t0 + step * i.unsigned_abs());
    }

    let last = t0 + step * 9;
    assert_eq!(reads.painted_at(last), (900, 600));
    assert!(!reads.is_painted(last));
    assert_eq!(reads.painted_at(last + PAINT_GRACE), (1100, 600));
    // Only what still counts is kept.
    assert!(reads.sizes.len() <= 3, "{:?}", reads.sizes);
  }

  /// Growing, the fill stays around what was painted until the window has
  /// had the time to paint the rest, then fades out over it, and only then
  /// can the window land.
  #[test]
  fn a_fill_fades_out_once_what_it_covers_is_painted() {
    let t0 = Instant::now();
    let target = at_size(1000, 600);
    let mut stretch =
      Stretch::at(Some(at_size(800, 600)), PeekResize::Fill, false);
    let place = |stretch: &mut Stretch, now| {
      stretch.note_target(&target, &target, now, false);
      let drawable = stretch.drawable(now, false).expect("was read");
      let sampled = sampled_size(&drawable, &target, None);
      (
        sampled,
        stretch.place_fill(&drawable, sampled, &target, &target, 0.0, now),
      )
    };
    let covering = past((800, 600));

    assert_eq!(place(&mut stretch, t0), ((800, 600), covering));

    // Resized but not painted: what it uncovered stays filled.
    stretch.note_actual(target.clone(), t0);
    assert_eq!(place(&mut stretch, t0), ((800, 600), covering));
    assert!(!stretch.is_settled(t0, &target));

    let painted = t0 + PAINT_GRACE;
    assert_eq!(place(&mut stretch, painted), ((1000, 600), covering));

    let (sampled, fading) = place(&mut stretch, painted + FILL_FADE / 2);
    assert_eq!((sampled, fading.right.from), ((1000, 600), 800));
    assert!(fading.right.opacity > 0.0 && fading.right.opacity < 1.0);
    assert_eq!(fading.bottom, covering.bottom);
    assert!(!stretch.is_settled(painted + FILL_FADE / 2, &target));

    let gone = painted + FILL_FADE;
    assert_eq!(place(&mut stretch, gone).1, past((1000, 600)));
    assert!(stretch.is_settled(gone, &target));
  }

  /// Drawn past its target by an overshooting easing, a window is filled
  /// around at full, its fade over or not: nothing else covers that part.
  #[test]
  fn an_overshoot_is_filled_at_full() {
    let t0 = Instant::now();
    let target = at_size(1000, 600);
    let mut stretch =
      Stretch::at(Some(at_size(800, 600)), PeekResize::Fill, false);
    let place = |stretch: &mut Stretch, actual: &Rect, rect, now| {
      let sampled = sampled_size(actual, rect, None);
      stretch.place_fill(actual, sampled, rect, &target, 0.0, now)
    };
    place(&mut stretch, &at_size(800, 600), &target, t0);
    stretch.note_actual(target.clone(), t0);
    let painted = t0 + PAINT_GRACE;
    stretch.note_target(&target, &target, painted, false);
    assert!(stretch.reached && stretch.right.fade.is_some());

    let over = at_size(1020, 600);
    assert_eq!(
      place(&mut stretch, &target, &over, painted),
      past((1000, 600))
    );

    // Nor does it fade anew once back: nothing was left to paint there.
    let gone = painted + FILL_FADE;
    place(&mut stretch, &target, &over, gone);
    stretch.note_target(&target, &target, gone, false);
    assert!(stretch.is_settled(gone, &target));
  }

  /// Growing on one axis and shrinking on the other, a window grown first
  /// has its fill fade out as it moves, once it has painted what it is to
  /// show, and lands only once it has shrunk too. With no color to cover
  /// what it loses, that is once it is done moving.
  #[test]
  fn a_window_grown_before_it_shrinks_fades_its_fill_as_it_moves() {
    let t0 = Instant::now();
    let target = at_size(1600, 300);
    let halfway = at_size(1200, 450);
    let mut stretch =
      Stretch::at(Some(at_size(800, 600)), PeekResize::Fill, true);
    let draw = |stretch: &mut Stretch, rect: &Rect, now| {
      stretch.note_target(&target, rect, now, false);
      let drawable = stretch.drawable(now, false).expect("was read");
      let sampled = sampled_size(&drawable, rect, None);
      let left = size_way_left(&at_size(800, 600), &target, rect);
      stretch.place_fill(&drawable, sampled, rect, &target, left, now)
    };

    draw(&mut stretch, &halfway, t0);
    stretch.note_actual(at_size(1600, 600), t0);
    assert_eq!(draw(&mut stretch, &halfway, t0), past((800, 450)));

    let painted = t0 + PAINT_GRACE;
    draw(&mut stretch, &halfway, painted);
    let fading = draw(&mut stretch, &halfway, painted + FILL_FADE / 2);
    assert_eq!(fading.right.from, 800);
    assert!(fading.right.opacity > 0.0 && fading.right.opacity < 1.0);
    assert!(!stretch.reached);

    let done = painted + FILL_FADE;
    draw(&mut stretch, &target, done);
    assert!(!stretch.takes_size(&at_size(800, 600), &target, 0.0));
    assert!(stretch.end_deferral(done) && !stretch.end_deferral(done));
    assert!(!stretch.is_settled(done, &target));

    stretch.note_actual(target.clone(), done);
    let landed = done + PAINT_GRACE;
    assert_eq!(draw(&mut stretch, &target, landed), past((1600, 300)));
    assert!(stretch.is_settled(landed, &target));
  }

  /// Most of the way there, a shrinking window has the fill fade in over
  /// what it loses, and is sent its size once that is covered whole: what
  /// its app drops there isn't seen, and it can land as it stops.
  #[test]
  fn a_shrinking_window_is_sent_its_size_once_what_it_loses_is_covered() {
    let t0 = Instant::now();
    let (begins, covers) = CUT_FILL_WAY;
    let (from, target) = (at_size(1000, 600), at_size(800, 600));
    let mut stretch =
      Stretch::at(Some(from.clone()), PeekResize::Fill, true);
    stretch.edge_colors = Some(grey());
    let place = |stretch: &mut Stretch, rect: &Rect, left| {
      let drawable = stretch.drawable(t0, false).expect("was read");
      let in_flight = (!stretch.deferred).then_some((800, 600));
      let sampled = sampled_size(&drawable, rect, in_flight);
      stretch.place_fill(&drawable, sampled, rect, &target, left, t0)
    };

    let early = at_size(900, 600);
    assert_eq!(place(&mut stretch, &early, begins), past((900, 600)));
    assert!(!stretch.takes_size(&from, &target, begins));

    let near = at_size(850, 600);
    let fading = place(&mut stretch, &near, f32::midpoint(begins, covers));
    assert_eq!(fading.right.from, 800);
    assert!((fading.right.opacity - 0.5).abs() < 0.01);
    assert_eq!(fading.bottom, past((850, 600)).bottom);

    assert_eq!(place(&mut stretch, &near, covers), past((800, 600)));
    assert!(stretch.takes_size(&from, &target, covers));
    assert!(stretch.end_deferral(t0));

    // Sent it, no more than it is sure to keep is drawn, the rest still
    // covered, until its app has resized.
    assert_eq!(place(&mut stretch, &near, covers), past((800, 600)));
    stretch.note_actual(target.clone(), t0);
    let painted = t0 + PAINT_GRACE;
    stretch.note_target(&target, &near, painted, false);
    assert!(stretch.reached && stretch.is_settled(painted, &target));
  }

  /// Sent its new size, a window is waited for anew, even one that was its
  /// target's size before: it may have been grown since.
  #[test]
  fn a_window_sent_its_size_is_yet_to_reach_it() {
    let t0 = Instant::now();
    let target = at_size(800, 600);
    let mut stretch =
      Stretch::at(Some(target.clone()), PeekResize::Fill, true);
    stretch.note_target(&target, &target, t0, false);
    assert!(stretch.reached);

    assert!(stretch.end_deferral(t0));
    assert!(!stretch.reached);
  }

  /// Shrinking, a window with nothing to fill lands without a fade, once
  /// it had the time to paint at its size. One yet to be sent it isn't
  /// waited for.
  #[test]
  fn a_shrunk_window_lands_once_painted() {
    let t0 = Instant::now();
    let target = at_size(800, 600);
    let mut stretch =
      Stretch::at(Some(at_size(1000, 600)), PeekResize::Fill, true);
    assert!(stretch.is_settled(t0, &target));

    stretch.deferred = false;
    assert!(!stretch.is_settled(t0, &target));
    assert!(stretch.is_short_of(&target));

    stretch.note_actual(target.clone(), t0);
    stretch.note_target(&target, &target, t0, false);
    assert!(!stretch.is_settled(t0, &target));
    assert!(!stretch.is_short_of(&target));

    let painted = t0 + PAINT_GRACE;
    stretch.note_target(&target, &target, painted, false);
    assert!(stretch.is_settled(painted, &target));
  }

  /// Resized live by a grab, a window is drawn at its size as read, and
  /// its fill doesn't fade.
  #[test]
  fn a_grabbed_window_is_drawn_as_read() {
    let t0 = Instant::now();
    let target = at_size(1000, 600);
    let mut stretch =
      Stretch::at(Some(at_size(800, 600)), PeekResize::Fill, false);
    let read = at_size(800, 600);
    stretch.place_fill(&read, (800, 600), &target, &target, 0.0, t0);
    stretch.note_actual(target.clone(), t0);

    assert_eq!(stretch.drawable(t0, true), Some(target.clone()));
    assert_eq!(stretch.drawable(t0, false), Some(at_size(800, 600)));

    let painted = t0 + PAINT_GRACE;
    stretch.note_target(&target, &target, painted, true);
    assert!(stretch.reached && stretch.is_settled(painted, &target));
  }

  /// Turned back mid-way, a filled window is sent its new size when that
  /// suits the new way, whatever suited the old one.
  #[test]
  fn a_kept_fill_is_deferred_as_its_new_way_says() {
    let t0 = Instant::now();
    let (small, large) = (at_size(800, 600), at_size(1000, 600));
    let turned = |from: &Rect, target: &Rect, was, now_deferred| {
      restretched(
        Some(Stretch::at(Some(from.clone()), PeekResize::Fill, was)),
        Some(PeekResize::Fill),
        now_deferred,
        || None,
        from,
        target,
        t0,
      )
      .is_some_and(|stretch| stretch.deferred)
    };

    assert!(turned(&large, &small, false, true));
    assert!(!turned(&small, &large, true, false));
  }

  /// Sent a size it is yet to report as it is headed elsewhere, a window
  /// may still take it, so no more than that is drawn for a while.
  #[test]
  fn a_size_still_in_flight_counts_once_turned_back() {
    let t0 = Instant::now();
    let (small, large) = (at_size(800, 600), at_size(1000, 600));
    let mut stretch =
      Stretch::at(Some(large.clone()), PeekResize::Fill, false);

    stretch.retarget(&small, &large, false, t0);
    assert_eq!(stretch.drawable(t0, false), Some(small));

    stretch.note_actual(large.clone(), t0);
    assert_eq!(stretch.drawable(t0 + PAINT_GRACE, false), Some(large));
  }

  /// With no color to fill with, a growing window is scaled instead; not
  /// one that shrinks, nor one whose fill has shown.
  #[test]
  fn a_growing_window_without_a_color_is_scaled() {
    let (small, large) = (at_size(800, 600), at_size(1000, 600));
    let is_filled =
      |actual: &Rect, target: &Rect, edit: fn(&mut Stretch)| {
        let mut stretch =
          Stretch::at(Some(actual.clone()), PeekResize::Fill, false);
        edit(&mut stretch);
        stretch.scale_if_colorless(target);
        // Still one to be filled, so its color is sampled as it lands.
        assert_eq!(stretch.resize(), PeekResize::Fill);
        stretch.is_filled()
      };

    assert!(!is_filled(&small, &large, |_| {}));
    assert!(is_filled(&large, &small, |_| {}));
    assert!(is_filled(&small, &large, |stretch| {
      stretch.right.gap = Some(800);
    }));
    assert!(is_filled(&small, &large, |stretch| {
      stretch.edge_colors = Some(grey());
    }));
  }

  /// One resized under a picture of itself from `from`, frozen.
  fn under_frozen_still(from: &Rect) -> Stretch {
    let mut stretch =
      Stretch::at(Some(from.clone()), PeekResize::Dissolve, false);
    stretch.cover_with_still();
    stretch.note_frozen();
    stretch
  }

  fn cover(stretch: &Stretch, now: Instant) -> Option<f32> {
    stretch.place_still(now).map(|still| still.cover)
  }

  /// Under a picture of itself, a window is sent its new size once that is
  /// frozen, growing or shrinking, and the picture covers it until its app
  /// has painted there, then fades out over that before it lands.
  #[test]
  fn a_window_dissolves_from_its_picture_into_its_new_content() {
    for target in [at_size(1000, 700), at_size(600, 500)] {
      let t0 = Instant::now();
      let from = at_size(800, 600);
      let mut stretch =
        Stretch::at(Some(from.clone()), PeekResize::Dissolve, false);
      stretch.cover_with_still();
      assert!(stretch.is_filled() && stretch.deferred);
      assert!(!stretch.takes_size(&from, &target, 0.0));

      stretch.note_frozen();
      assert!(stretch.takes_size(&from, &target, 1.0));
      assert!(stretch.end_deferral(t0));
      stretch.note_target(&target, &from, t0 + PAINT_GRACE, false);
      let still = stretch.place_still(t0 + PAINT_GRACE);
      let whole = StillPlace {
        size: (800, 600),
        cover: 1.0,
      };
      assert_eq!(still, Some(whole));

      let resized = t0 + PAINT_GRACE;
      stretch.note_actual(target.clone(), resized);
      stretch.note_target(&target, &target, resized, false);
      assert_eq!(cover(&stretch, resized), Some(1.0));

      let painted = resized + PAINT_GRACE;
      stretch.note_target(&target, &target, painted, false);
      let fading = cover(&stretch, painted + FILL_FADE / 2);
      assert!(fading.is_some_and(|cover| cover > 0.0 && cover < 1.0));
      assert!(!stretch.is_settled(painted, &target));

      let gone = painted + FILL_FADE;
      stretch.note_target(&target, &target, gone, false);
      assert_eq!(cover(&stretch, gone), None);
      assert!(stretch.is_settled(gone, &target));
    }
  }

  /// A window that doesn't take its new size shows as it is all the same.
  #[test]
  fn a_picture_fades_over_a_window_that_never_resizes() {
    let t0 = Instant::now();
    let (from, target) = (at_size(800, 600), at_size(300, 200));
    let mut stretch = under_frozen_still(&from);
    stretch.end_deferral(t0);

    stretch.note_target(&target, &target, t0 + STILL_WAIT / 2, false);
    assert_eq!(cover(&stretch, t0 + STILL_WAIT / 2), Some(1.0));
    let waited = t0 + STILL_WAIT;
    stretch.note_target(&target, &target, waited, false);
    assert_eq!(cover(&stretch, waited + FILL_FADE), Some(0.0));
  }

  /// Without its picture, e.g. as another tile is stacked over it, a
  /// window kept from its size is resized as a filled one: at once if it
  /// loses nothing, else once the fill covers that.
  #[test]
  fn a_window_that_lost_its_picture_is_filled() {
    let (small, large) = (at_size(800, 600), at_size(1000, 600));
    let (_, covers) = CUT_FILL_WAY;
    let lost = |from: &Rect| {
      let mut stretch =
        Stretch::at(Some(from.clone()), PeekResize::Dissolve, true);
      stretch.edge_colors = Some(grey());
      stretch.cover_with_still();
      stretch.note_still_lost();
      assert!(stretch.deferred);
      stretch
    };

    assert!(lost(&small).takes_size(&small, &large, 1.0));
    assert!(!lost(&large).takes_size(&large, &small, 1.0));
    assert!(lost(&large).takes_size(&large, &small, covers));
  }

  /// A motion done before its picture could be frozen ends without it: the
  /// window is resized now, and would change under it.
  #[test]
  fn a_picture_never_frozen_goes_as_the_window_is_resized() {
    let t0 = Instant::now();
    let mut stretch =
      Stretch::at(Some(at_size(800, 600)), PeekResize::Dissolve, false);
    stretch.cover_with_still();
    assert!(stretch.end_deferral(t0));
    assert!(!stretch.has_still());
  }

  /// Turned back under its picture, a window stays covered and is sent its
  /// size anew a tick later; once the picture fades, as a filled one.
  #[test]
  fn a_covered_window_is_sent_each_new_size() {
    let t0 = Instant::now();
    let (small, large) = (at_size(800, 600), at_size(1000, 600));
    let mut stretch = under_frozen_still(&small);
    assert!(stretch.end_deferral(t0));

    stretch.retarget(&large, &small, false, t0);
    assert!(stretch.takes_size(&large, &small, 1.0));
    assert!(stretch.end_deferral(t0));
    assert_eq!(cover(&stretch, t0), Some(1.0));

    let fading = t0 + STILL_WAIT;
    stretch.note_target(&small, &small, fading, false);
    stretch.retarget(&small, &large, false, fading);
    assert!(!stretch.deferred);
    stretch.retarget(&large, &small, true, fading);
    assert!(stretch.deferred && stretch.has_still());
    assert!(!stretch.takes_size(&large, &small, 1.0));
  }

  /// Filled, a window samples per axis no more than it was read at, its
  /// rect, and a size it is yet to report.
  #[test]
  fn a_filled_window_samples_the_smallest_size_it_is_sure_to_have() {
    let actual = Rect::from_xy(0, 0, 1000, 600);
    let rect = Rect::from_xy(0, 0, 980, 700);

    assert_eq!(sampled_size(&actual, &rect, None), (980, 600));

    // Sent 950 wide, not yet read back: it may land before the frame
    // shows.
    assert_eq!(
      sampled_size(&actual, &rect, [(950, 800), (990, 650)]),
      (950, 600)
    );
  }
}
