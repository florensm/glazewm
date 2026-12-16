//! Windows drawn scaled on their peeks as their size changes, their apps
//! resized behind them.

use std::time::{Duration, Instant};

use wm_platform::{Color, Rect};

use super::{Hold, PeekResize};
use crate::{traits::WindowGetters, wm_state::WmState};

/// How long a stretched window takes at least to ease back to the scale
/// of its rect over its target once it has grown (see [`Stretch`]): a few
/// frames, short of `window_resize`'s 150 ms.
const STRETCH_SETTLE: Duration = Duration::from_millis(80);

/// Whether a window going from `from` to `target`, drawn filled, is sent
/// its new size as its motion starts: only one growing on both axes,
/// whose new content then arrives under the cut. One that shrinks on
/// either axis keeps its size until it lands, cut at its tile, so its
/// content never falls short of the drawn frame.
pub(super) fn resizes_at_start(from: &Rect, target: &Rect) -> bool {
  target.width() >= from.width() && target.height() >= from.height()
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
  /// The real window's rect, as last read.
  pub(super) actual: Option<Rect>,
  /// Whether the window has been seen at its target's size, after which
  /// it is sampled whole: before, no larger than the target, as a resize
  /// still on its way there may land before the frame is composited.
  pub(super) reached: bool,
  /// The cover it was last drawn with, per axis.
  pub(super) cover: (f32, f32),
  /// How its cover eases back to 1, once it began to.
  settle: Option<Settle>,
  /// How it is drawn: filled, or scaled per axis or evenly.
  resize: PeekResize,
  /// Whether, filled, its window is sent its new size only as it lands
  /// (see [`resizes_at_start`]). Sampled as it is meanwhile.
  pub(super) deferred: bool,
  /// The window's edge color, as last sampled, which it is filled with
  /// (see [`note_fill_inputs`]).
  pub(super) edge_color: Option<Color>,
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
  /// as `resize` says, its new size sent only as it lands if `deferred`.
  pub(super) fn at(
    actual: Option<Rect>,
    resize: PeekResize,
    deferred: bool,
  ) -> Self {
    Self {
      actual,
      reached: false,
      cover: (1.0, 1.0),
      settle: None,
      resize,
      deferred: resize == PeekResize::Fill && deferred,
      edge_color: None,
      in_flight: None,
    }
  }

  pub(super) fn resize(&self) -> PeekResize {
    self.resize
  }

  /// Whether it is drawn filled rather than scaled (see [`PeekResize`]).
  pub(super) fn is_filled(&self) -> bool {
    self.resize == PeekResize::Fill
  }

  /// Whether, scaled, it is scaled evenly on both axes.
  pub(super) fn is_uniform(&self) -> bool {
    self.resize == PeekResize::Zoom
  }

  /// Notes at `now`, drawn at `rect`, whether the window has reached the
  /// size of `target`, from when its cover settles.
  pub(super) fn note_target(
    &mut self,
    target: &Rect,
    rect: &Rect,
    now: Instant,
  ) {
    if !self.reached
      && self
        .actual
        .as_ref()
        .is_some_and(|actual| is_same_size(actual, target))
    {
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

  /// Heads it for `target` instead of `from` at `now`: yet to reach it,
  /// its cover settling from what keeps the scale it was last drawn at.
  #[allow(clippy::cast_precision_loss)]
  fn retarget(&mut self, from: &Rect, target: &Rect, now: Instant) {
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

  /// Whether its scale has come to rest at `now`, drawn at `rect`, so it
  /// can land. One short of its target isn't waited for.
  pub(super) fn is_settled(&self, now: Instant, rect: &Rect) -> bool {
    !self.reached || self.cover_at(now, rect) == (1.0, 1.0)
  }
}

/// What is left of a cover easing back to 1, `elapsed` after it began to,
/// by time alone: fast at first, 0 from [`STRETCH_SETTLE`] on.
fn time_left(elapsed: Duration) -> f32 {
  let left =
    1.0 - (elapsed.as_secs_f32() / STRETCH_SETTLE.as_secs_f32()).min(1.0);

  left * left
}

/// What is left, along one axis, of the way from the length `start` a
/// window was drawn at as its cover began to settle to its `target`, drawn
/// `drawn` long: 1 where it began, 0 once there (or past it,
/// overshooting). The motion's own easing then paces the cover, so it ends
/// with it.
#[allow(clippy::cast_precision_loss)]
fn way_left(start: i32, target: i32, drawn: i32) -> f32 {
  let way = target - start;
  if way == 0 {
    return 0.0;
  }

  ((target - drawn) as f32 / way as f32).clamp(0.0, 1.0)
}

/// The size of a window, drawn filled at `rect`, that is sure to be drawn
/// (see `WindowPeek::place_filled`): per axis, the smallest of its size as
/// last read, `actual`, the rect's, and those of sizes it was sent and is
/// yet to report, `in_flight`.
pub(super) fn sampled_size(
  actual: &Rect,
  rect: &Rect,
  in_flight: impl IntoIterator<Item = (i32, i32)>,
) -> (i32, i32) {
  [
    (actual.width(), actual.height()),
    (rect.width(), rect.height()),
  ]
  .into_iter()
  .chain(in_flight)
  .fold((i32::MAX, i32::MAX), |(width, height), size| {
    (width.min(size.0), height.min(size.1))
  })
}

/// Notes on the peek of each window drawn filled its edge color, as last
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
        stretch.is_filled() || entry.hold != Hold::Free
      })
    })
    .filter_map(|(id, _)| {
      let native = state.window_by_id(*id)?.native().clone();
      let color =
        state.animation_manager.cached_edge_color(native.hwnd().0);
      Some((*id, color, state.grab.unlanded(native.id())))
    })
    .collect::<Vec<_>>();

  for (id, color, in_flight) in inputs {
    if let Some(stretch) = state
      .animation_manager
      .peeks
      .entries
      .get_mut(&id)
      .and_then(|entry| entry.stretch.as_mut())
    {
      stretch.edge_color = color.or(stretch.edge_color);
      stretch.in_flight = in_flight;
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
/// one for a window at `actual`, its new size sent as it lands if
/// `deferred`.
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
        kept.retarget(from, target, now);
      }
      kept
    }
    None => Stretch::at(actual(), resize, deferred),
  })
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use wm_platform::Rect;

  use super::{
    resizes_at_start, restretched, sampled_size, time_left, way_left,
    Stretch, STRETCH_SETTLE,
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
    stretch.note_target(&target, &Rect::from_xy(0, 0, 1000, 600), t0);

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

    stretch.note_target(&target, &target, t0);
    assert!(!stretch.reached && stretch.is_settled(t0, &target));
    assert_eq!(stretch.cover_at(t0, &target), (1.0, 1.0));

    // Reached wherever it is: only its size counts.
    stretch.actual = Some(Rect::from_xy(500, 50, 1200, 600));
    stretch.note_target(&target, &target, t0);
    assert!(stretch.reached);
    assert_eq!(stretch.cover_at(t0, &target), (1.5, 1.0));
    assert!(!stretch.is_settled(t0, &target));

    // Noted again later, it doesn't start over.
    let later = t0 + STRETCH_SETTLE;
    stretch.note_target(&target, &target, later);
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
      stretch.note_target(&old, &old, t0);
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
