//! Values the overview moves at the pace of whatever sent them moving: a
//! search's, a switch's, and so on.

use std::sync::Arc;

use crate::{
  overview::layout::{RectF, Spring},
  OverviewCurve, OverviewPace, OverviewSpringPace,
};

/// A number heading to its target at the pace it was sent there at: on a
/// spring, or along an eased curve.
///
/// The pace is taken only as its target changes, so a move under way
/// carries on at its own pace when something moving at another aims it
/// where it already heads.
#[derive(Clone, Debug)]
pub(crate) struct Glide {
  spring: Spring,

  /// The curve it follows rather than its spring, while it does.
  tween: Option<Tween>,

  /// Whether it may run past its target, as a bouncy spring or an
  /// overshooting curve has it; an opacity mustn't.
  overshoots: bool,
}

#[derive(Clone, Debug)]
struct Tween {
  from: f32,
  elapsed_ms: f32,
  duration_ms: f32,
  curve: Arc<OverviewCurve>,
}

impl Glide {
  /// One resting at `value`, settled once within `epsilon` of where it
  /// heads.
  pub fn new(value: f32, epsilon: f32) -> Self {
    Self {
      spring: Spring::new(value, 0.0, epsilon),
      tween: None,
      overshoots: true,
    }
  }

  /// One resting at `value` that never runs past where it heads, e.g. an
  /// opacity.
  pub fn steady(value: f32, epsilon: f32) -> Self {
    Self {
      overshoots: false,
      ..Self::new(value, epsilon)
    }
  }

  /// Where it is now.
  pub fn value(&self) -> f32 {
    self.spring.value
  }

  /// Where it heads.
  pub fn target(&self) -> f32 {
    self.spring.target
  }

  /// At `value` at once, at rest.
  pub fn snap(&mut self, value: f32) {
    self.tween = None;
    self.spring.snap(value);
  }

  /// Sends it to `target` at `pace`; there at once if `snap`.
  #[allow(clippy::float_cmp)]
  pub fn aim(&mut self, target: f32, pace: &OverviewPace, snap: bool) {
    if snap {
      self.snap(target);
      return;
    }
    if target == self.spring.target {
      return;
    }

    self.spring.target = target;
    match pace {
      OverviewPace::Curve { duration_ms, curve } if *duration_ms > 0.0 => {
        self.tween = Some(Tween {
          from: self.spring.value,
          elapsed_ms: 0.0,
          duration_ms: *duration_ms,
          curve: Arc::clone(curve),
        });
      }
      OverviewPace::Curve { .. } => {
        self.tween = None;
        self.drive(OverviewSpringPace::INSTANT);
      }
      OverviewPace::Spring(spring) => {
        self.tween = None;
        self.drive(*spring);
      }
    }
  }

  /// Knocks it about `distance` off where it heads, from where it springs
  /// back at `pace`.
  pub fn kick(&mut self, distance: f32, pace: OverviewSpringPace) {
    self.tween = None;
    self.drive(pace);
    self.spring.kick(distance);
  }

  /// Puts it `distance` past where it is, from where it heads on at
  /// `pace`, e.g. popping as it sets off.
  pub fn push(&mut self, distance: f32, pace: OverviewSpringPace) {
    self.tween = None;
    self.drive(pace);
    let velocity = self.spring.velocity();
    self
      .spring
      .take_over(self.spring.value + distance, velocity);
  }

  fn drive(&mut self, pace: OverviewSpringPace) {
    self.spring.retune(pace.settle_ms);
    self.spring.set_bounce(if self.overshoots {
      pace.bounce
    } else {
      0.0
    });
  }

  /// Advances by `dt` seconds. Returns whether it is still moving.
  pub fn step(&mut self, dt: f32) -> bool {
    let Some(tween) = &mut self.tween else {
      return self.spring.step(dt);
    };

    tween.elapsed_ms += dt * 1000.0;
    let progress = tween.elapsed_ms / tween.duration_ms;
    if progress >= 1.0 {
      self.snap(self.spring.target);
      return true;
    }

    let eased = tween.curve.at(progress);
    let eased = if self.overshoots {
      eased
    } else {
      eased.clamp(0.0, 1.0)
    };
    let value = tween.from + (self.spring.target - tween.from) * eased;
    // Kept up, so a spring taking over mid-way carries on as fast.
    let velocity = if dt > 0.0 {
      (value - self.spring.value) / dt
    } else {
      self.spring.velocity()
    };
    self.spring.take_over(value, velocity);
    true
  }
}

/// A rect whose every side glides toward its target.
#[derive(Clone, Debug)]
pub(crate) struct GlideRect {
  x: Glide,
  y: Glide,
  width: Glide,
  height: Glide,
}

impl GlideRect {
  /// One resting at `rect`.
  pub fn new(rect: RectF) -> Self {
    Self {
      x: Glide::new(rect.x, 0.25),
      y: Glide::new(rect.y, 0.25),
      width: Glide::new(rect.w, 0.25),
      height: Glide::new(rect.h, 0.25),
    }
  }

  fn sides(&mut self) -> [&mut Glide; 4] {
    [&mut self.x, &mut self.y, &mut self.width, &mut self.height]
  }

  /// Where it is now.
  pub fn value(&self) -> RectF {
    RectF::new(
      self.x.value(),
      self.y.value(),
      self.width.value(),
      self.height.value(),
    )
  }

  /// Where it heads.
  pub fn target(&self) -> RectF {
    RectF::new(
      self.x.target(),
      self.y.target(),
      self.width.target(),
      self.height.target(),
    )
  }

  /// Sends it to `rect` at `pace`; there at once if `snap`.
  pub fn aim(&mut self, rect: &RectF, pace: &OverviewPace, snap: bool) {
    let values = [rect.x, rect.y, rect.w, rect.h];
    for (side, value) in self.sides().into_iter().zip(values) {
      side.aim(value, pace, snap);
    }
  }

  /// Stops it where it is now.
  pub fn hold(&mut self) {
    for side in self.sides() {
      side.snap(side.value());
    }
  }

  /// Knocks it about `dx` and `dy` off where it heads, from where it
  /// springs back at `pace`.
  pub fn kick(&mut self, dx: f32, dy: f32, pace: OverviewSpringPace) {
    self.x.kick(dx, pace);
    self.y.kick(dy, pace);
  }

  /// Advances by `dt` seconds. Returns whether it is still moving.
  pub fn step(&mut self, dt: f32) -> bool {
    self
      .sides()
      .into_iter()
      .fold(false, |is_moving, side| side.step(dt) | is_moving)
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use super::{Glide, GlideRect};
  use crate::{
    overview::layout::RectF, OverviewCurve, OverviewPace,
    OverviewSpringPace,
  };

  const FRAME: f32 = 1.0 / 60.0;

  fn spring(settle_ms: f32, bounce: f32) -> OverviewPace {
    OverviewSpringPace { settle_ms, bounce }.into()
  }

  /// A straight line from 0 to 1, or one running to 1.5 halfway.
  fn curve(duration_ms: f32, overshoot: bool) -> OverviewPace {
    let samples = if overshoot {
      vec![0.0, 1.5, 1.0]
    } else {
      vec![0.0, 1.0]
    };
    OverviewPace::Curve {
      duration_ms,
      curve: Arc::new(OverviewCurve::new(samples)),
    }
  }

  fn settle(glide: &mut Glide) -> usize {
    (0..1000).take_while(|_| glide.step(FRAME)).count()
  }

  #[test]
  fn a_curve_takes_its_duration_along_its_shape() {
    let mut glide = Glide::new(0.0, 0.01);
    glide.aim(100.0, &curve(100.0, false), false);

    glide.step(0.05);
    assert!((glide.value() - 50.0).abs() < 1e-3, "{}", glide.value());
    glide.step(0.05);
    assert!((glide.value() - 100.0).abs() < f32::EPSILON);
    assert!(!glide.step(FRAME), "settled");
  }

  /// Sent elsewhere mid-way, a curve starts over from where it is.
  #[test]
  fn a_curve_sent_elsewhere_starts_over_from_where_it_is() {
    let mut glide = Glide::new(0.0, 0.01);
    let pace = curve(100.0, false);
    glide.aim(100.0, &pace, false);
    glide.step(0.05);

    glide.aim(0.0, &pace, false);
    glide.step(0.05);
    assert!((glide.value() - 25.0).abs() < 1e-3, "{}", glide.value());
  }

  /// Aimed where it already heads at another pace, a move carries on at
  /// its own.
  #[test]
  fn a_move_keeps_its_pace_when_aimed_where_it_heads() {
    let mut glide = Glide::new(0.0, 0.01);
    glide.aim(100.0, &curve(100.0, false), false);
    glide.step(0.05);
    glide.aim(100.0, &spring(1000.0, 0.0), false);
    glide.step(0.05);
    assert!((glide.value() - 100.0).abs() < f32::EPSILON);
  }

  /// A spring taking over from a curve mid-way carries on as fast,
  /// rather than starting from rest.
  #[test]
  fn a_spring_takes_over_from_a_curve_at_its_speed() {
    let mut glide = Glide::new(0.0, 0.01);
    glide.aim(100.0, &curve(100.0, false), false);
    glide.step(0.05);
    glide.aim(200.0, &spring(300.0, 0.0), false);

    let before = glide.value();
    glide.step(FRAME);
    // A line over 100 ms moves 1000 a second: over a frame, about 16.
    assert!(glide.value() - before > 10.0, "{}", glide.value());
  }

  #[test]
  fn a_steady_glide_never_runs_past_where_it_heads() {
    let mut steady = Glide::steady(0.0, 0.002);
    let mut free = Glide::new(0.0, 0.002);
    for glide in [&mut steady, &mut free] {
      glide.aim(1.0, &curve(100.0, true), false);
      glide.step(0.05);
    }
    assert!((steady.value() - 1.0).abs() < f32::EPSILON);
    assert!(free.value() > 1.4);

    let (mut steady, mut free) =
      (Glide::steady(0.0, 0.002), Glide::new(0.0, 0.002));
    let mut peaks = [0.0_f32; 2];
    for (glide, peak) in
      [&mut steady, &mut free].into_iter().zip(&mut peaks)
    {
      glide.aim(1.0, &spring(300.0, 0.6), false);
      for _ in 0..60 {
        glide.step(FRAME);
        *peak = peak.max(glide.value());
      }
    }
    assert!(peaks[0] <= 1.0, "{peaks:?}");
    assert!(peaks[1] > 1.05, "{peaks:?}");
  }

  #[test]
  fn no_length_moves_at_once() {
    for pace in [curve(0.0, false), spring(0.0, 0.0)] {
      let mut glide = Glide::new(0.0, 0.01);
      glide.aim(100.0, &pace, false);
      assert_eq!(settle(&mut glide), 1);
      assert!((glide.value() - 100.0).abs() < f32::EPSILON);
    }
  }

  /// A push sets it off past where it is, and it heads back at the
  /// spring given.
  #[test]
  fn a_pushed_glide_heads_back() {
    let mut glide = Glide::steady(0.0, 0.0005);
    glide.push(
      0.06,
      OverviewSpringPace {
        settle_ms: 300.0,
        bounce: 0.0,
      },
    );
    assert!((glide.value() - 0.06).abs() < f32::EPSILON);
    assert!(settle(&mut glide) > 5);
    assert!(glide.value().abs() < f32::EPSILON);
  }

  /// A config's spring moves the overview's springs as it would itself,
  /// from the bounce they top out at.
  #[test]
  fn a_spring_pace_moves_as_its_spring() {
    let (damping, stiffness) = (0.5_f32, 800.0_f32);
    let pace = OverviewSpringPace::of_spring(damping, stiffness);
    assert!((pace.bounce - 0.5).abs() < 1e-6);

    let mut glide = Glide::new(0.0, 1e-4);
    glide.aim(1.0, &pace.into(), false);
    glide.step(0.1);

    let omega = stiffness.sqrt();
    let (decay, ringing) =
      (damping * omega, omega * (1.0 - damping * damping).sqrt());
    let exact = 1.0
      - (-decay * 0.1).exp()
        * ((ringing * 0.1).cos()
          + decay / ringing * (ringing * 0.1).sin());
    assert!((glide.value() - exact).abs() < 1e-4, "{}", glide.value());

    let critical = OverviewSpringPace::of_spring(1.0, stiffness);
    let overdamped = OverviewSpringPace::of_spring(2.0, stiffness);
    assert!(critical.bounce.abs() < f32::EPSILON);
    assert!(overdamped.bounce.abs() < f32::EPSILON);
    assert!(overdamped.settle_ms > critical.settle_ms * 2.0);
    assert!(
      (OverviewSpringPace::of_spring(0.0, stiffness).bounce - 0.8).abs()
        < 1e-6
    );
  }

  /// A rect held mid-flight stays where it was, for a zoom to set off
  /// from.
  #[test]
  fn a_held_rect_stops_where_it_is() {
    let mut rect = GlideRect::new(RectF::new(0.0, 0.0, 100.0, 100.0));
    rect.aim(
      &RectF::new(500.0, 0.0, 100.0, 100.0),
      &spring(300.0, 0.0),
      false,
    );
    rect.step(FRAME);
    rect.step(FRAME);

    let held = rect.value();
    assert!(held.x > 0.0 && held.x < 500.0, "not mid-flight");
    rect.hold();

    assert!(!rect.step(FRAME));
    assert_eq!(rect.value(), held);
    assert_eq!(rect.target(), held);
  }
}
