use std::time::Instant;

use wm_common::{
  EasingFunction, WindowTransitionParams, WindowTransitionStyle,
};
use wm_platform::Rect;

use crate::animation::{
  manager::OPEN_PAINT_GRACE, state::WindowAnimationState,
};

/// Pixels a transit's clock travels per unit of its entry track.
///
/// The clock's rects stand for the amount in, so that its early
/// completion stays below a pixel (see `WindowAnimationState`) and a
/// spring's speed carries over through `WindowAnimationState::retargeted`.
const AMOUNT_SCALE: f32 = 10_000.0;

/// Shortest a transit lasts, unless its transition is instant: one frame
/// at 60 Hz.
const MIN_DURATION_MS: u32 = 17;

/// Largest scale a zoom is drawn at while an overshooting easing carries
/// it past its rest: enough for a visible bounce, small enough that it
/// only grazes its neighbours' gaps.
const MAX_ZOOM_SCALE: f32 = 1.05;

/// Which way a window's entry track runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
  In,
  Out,
}

impl Direction {
  /// The amount in the track runs to.
  fn end(self) -> f32 {
    match self {
      Self::In => 1.0,
      Self::Out => 0.0,
    }
  }

  fn opposite(self) -> Self {
    match self {
      Self::In => Self::Out,
      Self::Out => Self::In,
    }
  }
}

/// A window entering or leaving: zoomed, slid or faded by how far its
/// entry track has run.
#[derive(Clone, Debug)]
pub struct Transit {
  pub direction: Direction,
  pub style: WindowTransitionStyle,
  /// Opacity at the away end, as a fraction of the window's own.
  pub away_opacity: f32,
  /// For a zoom, its scale at the away end.
  pub away_scale: f32,
  /// How far in the window was when this transit began: 0 for an open,
  /// 1 for a close, anything between for one turned round mid-way.
  pub from: f32,
  /// Runs 0 to 1 over the transition's duration and easing. Its rects
  /// stand for the amount in (see [`AMOUNT_SCALE`]); only its progress is
  /// read.
  pub clock: WindowAnimationState,
}

impl Transit {
  /// A transit `direction` from `from` in, over `params`' duration scaled
  /// by how far it has to go (at least one frame). Its clock is unstarted.
  pub fn new(
    direction: Direction,
    params: &WindowTransitionParams,
    from: f32,
  ) -> Self {
    let clock = WindowAnimationState::new_movement(
      amount_rect(from),
      amount_rect(direction.end()),
      scaled_duration_ms(params.duration_ms, direction.end() - from),
      params.easing.clone(),
    );

    Self {
      direction,
      style: params.style.clone(),
      away_opacity: params.away_opacity,
      away_scale: params.away_scale,
      from,
      clock,
    }
  }

  /// The transit of a window opening by `params`, or `None` when it would
  /// show nothing: a stationary style other than a zoom, at full opacity
  /// throughout, which then opens at once.
  ///
  /// A plain fade holds at the start for `OPEN_PAINT_GRACE`, so the app
  /// paints before it shows. Slides and zooms show nothing there, so
  /// start at once.
  pub fn opening(params: &WindowTransitionParams) -> Option<Self> {
    if shows_nothing(params) {
      return None;
    }

    let is_fade = params.style.is_stationary()
      && params.style != WindowTransitionStyle::Zoom
      && !params.style.is_turned();
    let mut transit = Self::new(Direction::In, params, 0.0);
    if is_fade {
      transit.clock.start_delay = OPEN_PAINT_GRACE;
    }

    Some(transit)
  }

  /// The transit of a window closing or minimizing by `params`, from all
  /// the way in, or `None` when it would show nothing, which then goes at
  /// once.
  pub fn leaving(params: &WindowTransitionParams) -> Option<Self> {
    (!shows_nothing(params))
      .then(|| Self::new(Direction::Out, params, 1.0))
  }

  /// How far in the window is at `now`: 0 away, 1 at rest, past either
  /// while an overshooting easing carries it beyond.
  pub fn amount_at(&self, now: Instant) -> f32 {
    let progress = self.clock.eased_progress_at(now);

    match self.direction {
      Direction::In => self.from + (1.0 - self.from) * progress,
      Direction::Out => self.from * (1.0 - progress),
    }
  }

  pub fn is_complete(&self) -> bool {
    self.clock.is_complete()
  }

  /// Where a window resting at `rest` is drawn at `now`, and at what
  /// fraction of its opacity (see [`transit_frame`]).
  pub fn frame_at(
    &self,
    rest: &Rect,
    now: Instant,
  ) -> Option<(Rect, f32)> {
    transit_frame(
      rest,
      &self.style,
      self.away_opacity,
      self.away_scale,
      self.amount_at(now),
    )
  }

  /// All a window resting at `rest` may be drawn over by this transit (see
  /// [`transit_reach`]).
  pub fn reach(&self, rest: &Rect) -> Rect {
    transit_reach(rest, &self.style, self.clock.easing.can_overshoot())
  }

  /// This transit carried on from where it is at `now` to its end over
  /// `duration_ms`, at the speed it has there, keeping what is left of its
  /// start delay: so it ends with a motion retargeted to last as long,
  /// rather than before it. Its clock runs from `now` if this one's did.
  #[must_use]
  pub fn retimed(&self, duration_ms: u32, now: Instant) -> Self {
    let total = self.clock.start_delay + self.clock.duration;
    let elapsed = total.saturating_sub(self.clock.remaining_at(now));
    let mut clock = self.clock.retargeted(
      self.clock.target_rect.clone(),
      duration_ms,
      self.clock.easing.clone(),
      now,
    );
    clock.start_delay = self.clock.start_delay.saturating_sub(elapsed);
    if self.clock.is_running() {
      clock.start_clock(now);
    }

    Self {
      from: self.amount_at(now),
      clock,
      ..self.clone()
    }
  }

  /// The transit the other way, from where this one is at `now`, over
  /// `params`' duration scaled by how far it has left to go (at least
  /// one frame). Its clock is unstarted: the caller starts it at `now`.
  ///
  /// A spring keeps the speed this one has at `now`, so it carries on a
  /// moment before turning round; other easings start from rest.
  pub fn reversed(
    &self,
    params: &WindowTransitionParams,
    now: Instant,
  ) -> Self {
    let mut reversed =
      Self::new(self.direction.opposite(), params, self.amount_at(now));

    if matches!(params.easing, EasingFunction::Spring(_)) {
      reversed.clock = self.clock.retargeted(
        reversed.clock.target_rect.clone(),
        scaled_duration_ms(
          params.duration_ms,
          reversed.direction.end() - reversed.from,
        ),
        params.easing.clone(),
        now,
      );
    }

    reversed
  }
}

/// Whether `params` change nothing on screen: no slide, no zoom (a zoom
/// from full size is none), no turn and full opacity throughout.
fn shows_nothing(params: &WindowTransitionParams) -> bool {
  let zooms =
    params.style == WindowTransitionStyle::Zoom && params.away_scale < 1.0;

  params.style.is_stationary()
    && !zooms
    && !params.style.is_turned()
    && params.away_opacity >= 1.0
}

/// Where a window resting at `rest` is drawn when `amount` in, and at
/// what fraction of its opacity. `None` while it has no size.
///
/// A zoom scales from `away_scale` at 0 to full size at 1, and past it
/// (up to [`MAX_ZOOM_SCALE`]) for an amount past 1. Every other style
/// stops at its rest. A turned style's frame is its rest: the turn is
/// drawn over it by a `TurnedStandIn` (see `peek_view::turn`).
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn transit_frame(
  rest: &Rect,
  style: &WindowTransitionStyle,
  away_opacity: f32,
  away_scale: f32,
  amount: f32,
) -> Option<(Rect, f32)> {
  let (width, height) = (rest.width(), rest.height());
  if width <= 0 || height <= 0 {
    return None;
  }

  let overshot = amount.max(0.0);
  let amount = amount.clamp(0.0, 1.0);
  let away = |extent: i32| (extent as f32 * (1.0 - amount)).round() as i32;
  let moved = |dx: i32, dy: i32| {
    rest.translate_to_coordinates(rest.x() + dx, rest.y() + dy)
  };

  let frame = match style {
    WindowTransitionStyle::None
    | WindowTransitionStyle::Flip
    | WindowTransitionStyle::Door
    | WindowTransitionStyle::Spin => rest.clone(),
    WindowTransitionStyle::Zoom => {
      let scale = zoom_scale(away_scale, overshot);
      let inset =
        |extent: i32| (extent as f32 * (1.0 - scale) / 2.0).round() as i32;
      let (dx, dy) = (inset(width), inset(height));
      let (left, top) = (rest.left + dx, rest.top + dy);
      let (right, bottom) = (rest.right - dx, rest.bottom - dy);
      if right <= left || bottom <= top {
        return None;
      }

      Rect::from_ltrb(left, top, right, bottom)
    }
    WindowTransitionStyle::SlideRight => moved(away(width), 0),
    WindowTransitionStyle::SlideLeft => moved(-away(width), 0),
    WindowTransitionStyle::SlideTop => moved(0, -away(height)),
    WindowTransitionStyle::SlideBottom => moved(0, away(height)),
  };

  let opacity =
    (away_opacity + (1.0 - away_opacity) * amount).clamp(0.0, 1.0);

  Some((frame, opacity))
}

/// A zoom's scale `amount` in from `away_scale`, at most
/// [`MAX_ZOOM_SCALE`].
fn zoom_scale(away_scale: f32, amount: f32) -> f32 {
  let away_scale = away_scale.clamp(0.0, 1.0);
  (away_scale + (1.0 - away_scale) * amount).clamp(0.0, MAX_ZOOM_SCALE)
}

/// All a window resting at `rest` may be drawn over as it enters or leaves
/// by `style` (see [`transit_frame`]): its rect, the rect a slide comes
/// from and, for a zoom that `overshoots`, its largest frame. Every amount
/// in between draws within them.
pub fn transit_reach(
  rest: &Rect,
  style: &WindowTransitionStyle,
  overshoots: bool,
) -> Rect {
  let reach = transit_frame(rest, style, 1.0, 0.0, 0.0)
    .map_or_else(|| rest.clone(), |(away, _)| rest.union(&away));

  if overshoots && *style == WindowTransitionStyle::Zoom {
    let widest = transit_frame(rest, style, 1.0, 0.0, f32::MAX);
    widest.map_or(reach.clone(), |(widest, _)| reach.union(&widest))
  } else {
    reach
  }
}

/// A clock rect standing for `amount` in (see [`AMOUNT_SCALE`]).
#[allow(clippy::cast_possible_truncation)]
fn amount_rect(amount: f32) -> Rect {
  Rect::from_xy((amount * AMOUNT_SCALE).round() as i32, 0, 0, 0)
}

/// `duration_ms` scaled by `left`, the part of the track left to go, at
/// least [`MIN_DURATION_MS`] unless it is 0.
#[allow(
  clippy::cast_possible_truncation,
  clippy::cast_precision_loss,
  clippy::cast_sign_loss
)]
fn scaled_duration_ms(duration_ms: u32, left: f32) -> u32 {
  if duration_ms == 0 {
    return 0;
  }

  let scaled = (duration_ms as f32 * left.abs().clamp(0.0, 1.0)).round();
  (scaled as u32).max(MIN_DURATION_MS)
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use wm_common::SpringParams;

  use super::*;

  fn rest() -> Rect {
    Rect::from_ltrb(100, 50, 900, 650)
  }

  fn frame_at(style: &WindowTransitionStyle, amount: f32) -> Option<Rect> {
    transit_frame(&rest(), style, 1.0, 0.0, amount).map(|(frame, _)| frame)
  }

  fn opacity_at(away_opacity: f32, amount: f32) -> Option<f32> {
    transit_frame(
      &rest(),
      &WindowTransitionStyle::None,
      away_opacity,
      0.0,
      amount,
    )
    .map(|(_, opacity)| opacity)
  }

  fn params(easing: EasingFunction) -> WindowTransitionParams {
    WindowTransitionParams {
      duration_ms: 200,
      easing,
      style: WindowTransitionStyle::Zoom,
      away_opacity: 0.0,
      away_scale: 0.0,
    }
  }

  fn linear() -> EasingFunction {
    EasingFunction::CubicBezier(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0)
  }

  fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-3, "{actual} vs {expected}");
  }

  const SLIDES: [WindowTransitionStyle; 4] = [
    WindowTransitionStyle::SlideRight,
    WindowTransitionStyle::SlideLeft,
    WindowTransitionStyle::SlideTop,
    WindowTransitionStyle::SlideBottom,
  ];

  #[test]
  fn zoom_insets_from_the_centre() {
    let zoom = WindowTransitionStyle::Zoom;
    assert_eq!(frame_at(&zoom, 1.0), Some(rest()));
    assert_eq!(
      frame_at(&zoom, 0.5),
      Some(Rect::from_ltrb(300, 200, 700, 500))
    );
    assert_eq!(frame_at(&zoom, 0.0), None);

    let odd = Rect::from_xy(100, 50, 801, 601);
    assert_eq!(
      transit_frame(&odd, &zoom, 1.0, 0.0, 1.0).map(|(frame, _)| frame),
      Some(odd)
    );
  }

  #[test]
  fn zoom_starts_from_its_away_scale() {
    let zoom = WindowTransitionStyle::Zoom;
    let at = |amount| {
      transit_frame(&rest(), &zoom, 0.0, 0.8, amount)
        .map(|(frame, _)| frame)
    };

    assert_eq!(at(0.0), Some(Rect::from_ltrb(180, 110, 820, 590)));
    assert_eq!(at(0.5), Some(Rect::from_ltrb(140, 80, 860, 620)));
    assert_eq!(at(1.0), Some(rest()));
  }

  #[test]
  fn only_a_zoom_overshoots_and_no_further_than_its_cap() {
    let zoom = WindowTransitionStyle::Zoom;
    let over = |style, amount| {
      transit_frame(&rest(), style, 1.0, 0.8, amount)
        .map(|(frame, _)| frame)
    };

    // 0.8 + 0.2 * 1.2 = 1.04: 16 px wider and 12 px taller per side.
    assert_eq!(over(&zoom, 1.2), Some(Rect::from_ltrb(84, 38, 916, 662)));
    assert_eq!(
      over(&zoom, 100.0),
      Some(Rect::from_ltrb(80, 35, 920, 665))
    );
    for slide in &SLIDES {
      assert_eq!(over(slide, 1.2), Some(rest()), "{slide:?}");
    }

    let reach = transit_reach(&rest(), &zoom, true);
    assert_eq!(reach, Rect::from_ltrb(80, 35, 920, 665));
    assert_eq!(transit_reach(&rest(), &zoom, false), rest());
  }

  #[test]
  fn a_zoom_from_full_size_at_full_opacity_shows_nothing() {
    let with = |away_scale| WindowTransitionParams {
      away_scale,
      away_opacity: 1.0,
      ..params(linear())
    };

    assert!(Transit::opening(&with(1.0)).is_none());
    assert!(Transit::leaving(&with(1.0)).is_none());
    assert!(Transit::opening(&with(0.8)).is_some());
  }

  #[test]
  fn a_turned_style_rests_in_place_and_always_plays() {
    for style in [
      WindowTransitionStyle::Flip,
      WindowTransitionStyle::Door,
      WindowTransitionStyle::Spin,
    ] {
      assert_eq!(frame_at(&style, 0.0), Some(rest()), "{style:?}");
      assert_eq!(transit_reach(&rest(), &style, true), rest());

      let params = WindowTransitionParams {
        style: style.clone(),
        away_opacity: 1.0,
        ..params(linear())
      };
      let opening = Transit::opening(&params).expect("a turn plays");
      assert_eq!(opening.clock.start_delay, Duration::ZERO, "{style:?}");
      assert!(Transit::leaving(&params).is_some(), "{style:?}");
    }
  }

  #[test]
  fn slides_come_in_from_their_edge() {
    assert_eq!(
      frame_at(&WindowTransitionStyle::SlideRight, 0.25),
      Some(Rect::from_ltrb(700, 50, 1500, 650))
    );
    assert_eq!(
      frame_at(&WindowTransitionStyle::SlideTop, 0.5),
      Some(Rect::from_ltrb(100, -250, 900, 350))
    );
    for slide in &SLIDES {
      assert_eq!(frame_at(slide, 1.0), Some(rest()), "{slide:?}");
    }
  }

  #[test]
  fn a_transit_reaches_where_a_slide_comes_from() {
    assert_eq!(
      transit_reach(&rest(), &WindowTransitionStyle::SlideRight, false),
      Rect::from_ltrb(100, 50, 1700, 650)
    );
    assert_eq!(
      transit_reach(&rest(), &WindowTransitionStyle::SlideTop, false),
      Rect::from_ltrb(100, -550, 900, 650)
    );
    for style in [WindowTransitionStyle::Zoom, WindowTransitionStyle::None]
    {
      assert_eq!(
        transit_reach(&rest(), &style, false),
        rest(),
        "{style:?}"
      );
    }
    for amount in [0.0, 0.3, 0.7, 1.0] {
      for slide in &SLIDES {
        let reach = transit_reach(&rest(), slide, false);
        assert!(
          frame_at(slide, amount).is_some_and(|frame| reach
            .intersection(&frame)
            .is_some_and(|shared| shared == frame)),
          "{slide:?} at {amount}"
        );
      }
    }
  }

  #[test]
  fn none_stays_at_rest() {
    for amount in [0.0, 0.3, 1.0] {
      assert_eq!(
        frame_at(&WindowTransitionStyle::None, amount),
        Some(rest())
      );
    }
  }

  #[test]
  fn opacity_runs_from_the_away_end() {
    assert!(opacity_at(0.0, 0.5).is_some_and(|o| (o - 0.5).abs() < 1e-6));
    for amount in [0.0, 0.5, 1.0] {
      assert!(
        opacity_at(1.0, amount).is_some_and(|o| (o - 1.0).abs() < 1e-6)
      );
    }
    assert!(opacity_at(0.4, 0.0).is_some_and(|o| (o - 0.4).abs() < 1e-6));
  }

  #[test]
  fn amount_runs_along_the_clock() {
    let t0 = Instant::now();
    let now = t0 + Duration::from_millis(50);
    let opening = Transit::new(Direction::In, &params(linear()), 0.0);
    let closing = Transit::new(Direction::Out, &params(linear()), 1.0);
    opening.clock.start_clock(t0);
    closing.clock.start_clock(t0);

    assert_near(opening.amount_at(now), 0.25);
    assert_near(closing.amount_at(now), 0.75);
  }

  #[test]
  fn reversed_turns_round_where_it_is() {
    let t0 = Instant::now();
    let at = |ms| t0 + Duration::from_millis(ms);
    let opening = Transit::new(Direction::In, &params(linear()), 0.0);
    opening.clock.start_clock(t0);

    let closing = opening.reversed(&params(linear()), at(50));
    assert_eq!(closing.direction, Direction::Out);
    assert_near(closing.from, 0.25);
    assert_eq!(closing.clock.duration, Duration::from_millis(50));

    // Reversed again before a frame: back in, from the same amount.
    let reopening = closing.reversed(&params(linear()), at(50));
    assert_eq!(reopening.direction, Direction::In);
    assert_near(reopening.from, 0.25);
    reopening.clock.start_clock(at(50));
    assert_near(reopening.amount_at(at(50)), 0.25);

    closing.clock.start_clock(at(50));
    assert_near(closing.amount_at(at(50)), 0.25);
    assert_near(closing.amount_at(at(75)), 0.125);
    assert_near(closing.amount_at(at(100)), 0.0);
    assert!(closing.clock.eased_progress_at(at(100)) >= 1.0);
  }

  #[test]
  fn opening_matches_the_old_path() {
    let with = |style, away_opacity| WindowTransitionParams {
      style,
      away_opacity,
      ..params(linear())
    };

    assert!(
      Transit::opening(&with(WindowTransitionStyle::None, 1.0)).is_none()
    );

    let fade = Transit::opening(&with(WindowTransitionStyle::None, 0.0));
    assert_eq!(
      fade.map(|transit| transit.clock.start_delay),
      Some(OPEN_PAINT_GRACE)
    );

    for style in SLIDES.into_iter().chain([WindowTransitionStyle::Zoom]) {
      let transit = Transit::opening(&with(style.clone(), 1.0));
      assert!(
        transit.is_some_and(|transit| transit.direction == Direction::In
          && transit.from == 0.0
          && transit.clock.start_delay.is_zero()),
        "{style:?}"
      );
    }
  }

  #[test]
  fn leaving_matches_the_old_path() {
    let with = |style, away_opacity| WindowTransitionParams {
      style,
      away_opacity,
      ..params(linear())
    };

    assert!(
      Transit::leaving(&with(WindowTransitionStyle::None, 1.0)).is_none()
    );

    let styles = SLIDES.into_iter().chain([WindowTransitionStyle::Zoom]);
    for (style, away_opacity) in styles
      .map(|style| (style, 1.0))
      .chain([(WindowTransitionStyle::None, 0.0)])
    {
      let transit = Transit::leaving(&with(style.clone(), away_opacity));
      assert!(
        transit.is_some_and(|transit| transit.direction == Direction::Out
          && (transit.from - 1.0).abs() < f32::EPSILON
          && transit.clock.start_delay.is_zero()),
        "{style:?}"
      );
    }
  }

  #[test]
  fn reversed_spring_keeps_its_momentum() {
    let spring = || EasingFunction::Spring(SpringParams::default());
    let t0 = Instant::now();
    let now = t0 + Duration::from_millis(40);
    let opening = Transit::new(Direction::In, &params(spring()), 0.0);
    opening.clock.start_clock(t0);
    let amount = opening.amount_at(now);
    assert!(amount > 0.1 && amount < 0.9, "{amount}");

    let closing = opening.reversed(&params(spring()), now);
    let EasingFunction::Spring(spring) = closing.clock.easing else {
      panic!("not a spring");
    };
    // Its progress runs toward 0 in, so heading in still is backwards.
    assert!(spring.initial_velocity < 0.0);

    closing.clock.start_clock(now);
    assert_near(closing.amount_at(now), amount);
    assert!(closing.amount_at(now + Duration::from_millis(5)) > amount);
  }

  /// Retimed mid-way, an opening carries on from where it is, never
  /// back from the start, and ends when the new duration says.
  #[test]
  fn a_retimed_opening_carries_on_to_its_new_end() {
    let start = Instant::now();
    let opening = Transit::new(Direction::In, &params(linear()), 0.0);
    opening.clock.start_clock(start);
    let now = start + Duration::from_millis(100);
    let amount = opening.amount_at(now);

    let retimed = opening.retimed(400, now);
    assert_near(retimed.amount_at(now), amount);
    assert!(retimed.amount_at(now + Duration::from_millis(200)) > amount);
    assert!(retimed.amount_at(now + Duration::from_millis(200)) < 1.0);
    assert_near(retimed.amount_at(now + Duration::from_millis(400)), 1.0);
  }
}
