use std::time::{Duration, Instant};

use wm_common::{DropIndicatorAnimationConfig, EasingFunction};
use wm_platform::{DropIndicatorMotion, Glide, GlideCurve};

/// Calculates the animation progress at an explicit `now` instant (0.0 to
/// 1.0).
///
/// Allows callers to supply a predictive timestamp (e.g. vsync wake-up
/// time plus an estimated pipeline offset) so the computed position aligns
/// with the DWM composition event rather than the moment `update_internal`
/// runs. Uses `saturating_duration_since` so a `now` that precedes
/// `start_time` (possible on the first frame when `pipeline_offset` >
/// elapsed) returns `0.0` instead of panicking.
pub fn animation_progress_at(
  start_time: Instant,
  duration: Duration,
  now: Instant,
) -> f32 {
  let elapsed = now.saturating_duration_since(start_time);

  if elapsed >= duration {
    return 1.0;
  }

  // Sub-millisecond, so that frames of a fast display each move.
  let progress = elapsed.as_secs_f32() / duration.as_secs_f32();
  progress.clamp(0.0, 1.0)
}

/// Applies an easing function to a linear progress value (0.0 to 1.0).
///
/// A spring's progress is the share of its own duration (see
/// `EasingFunction::duration_ms`) that has passed.
pub fn apply_easing(progress: f32, easing: &EasingFunction) -> f32 {
  match easing {
    EasingFunction::EaseOutSpring => ease_out_spring(progress),
    EasingFunction::CubicBezier(x1, y1, x2, y2) => {
      cubic_bezier(*x1, *y1, *x2, *y2, progress)
    }
    EasingFunction::Spring(spring) => {
      if progress >= 1.0 {
        return 1.0;
      }

      spring.value_at(progress * spring.duration().as_secs_f32())
    }
  }
}

/// How the drop indicator moves when set up as `config`.
pub fn drop_indicator_motion(
  config: &DropIndicatorAnimationConfig,
) -> DropIndicatorMotion {
  let ms = |ms| if config.enabled { ms } else { 0 };

  DropIndicatorMotion {
    glide: glide(ms(config.duration_ms), &config.easing),
    fade_in: Duration::from_millis(ms(config.fade_in_ms).into()),
  }
}

/// Steps a glide is given in when the compositor can't draw its curve.
const GLIDE_STEPS: u16 = 60;

/// A motion of `duration_ms` along `easing`, for the compositor to play.
/// `None` if it takes no time.
fn glide(duration_ms: u32, easing: &EasingFunction) -> Option<Glide> {
  let duration_ms = easing.duration_ms(duration_ms);
  if duration_ms == 0 {
    return None;
  }

  let curve = match easing {
    EasingFunction::CubicBezier(x1, y1, x2, y2)
      if !easing.can_overshoot() =>
    {
      GlideCurve::Bezier([*x1, *y1, *x2, *y2])
    }
    _ => GlideCurve::Steps(
      (1..=GLIDE_STEPS)
        .map(|step| {
          apply_easing(f32::from(step) / f32::from(GLIDE_STEPS), easing)
        })
        .collect(),
    ),
  };

  Some(Glide {
    duration: Duration::from_millis(duration_ms.into()),
    curve,
  })
}

/// Evaluates a CSS cubic bezier at the given `x` progress (0.0 to 1.0).
///
/// Control points `(x1, y1)` and `(x2, y2)` define the curve between the
/// implicit anchors `(0, 0)` and `(1, 1)`. Uses Newton-Raphson iteration
/// to find the curve parameter `t` such that `Bx(t) = x`, then returns
/// `By(t)`.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
  let cx = 3.0 * x1;
  let bx = 3.0 * (x2 - x1) - cx;
  let ax = 1.0 - cx - bx;

  let cy = 3.0 * y1;
  let by_ = 3.0 * (y2 - y1) - cy;
  let ay = 1.0 - cy - by_;

  let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
  let slope_x = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
  let sample_y = |t: f32| ((ay * t + by_) * t + cy) * t;

  let mut t = x;
  for _ in 0..8 {
    let dx = slope_x(t);
    if dx.abs() < 1e-6 {
      break;
    }
    t = (t - (sample_x(t) - x) / dx).clamp(0.0, 1.0);
  }

  sample_y(t)
}

/// Exponentially-decaying spring easing function.
///
/// Produces an underdamped spring effect: the value overshoots past 1.0,
/// oscillates, and settles. Runs to full wall-clock duration (not cut off
/// at 99%) to preserve the bounce.
fn ease_out_spring(t: f32) -> f32 {
  if t <= 0.0 {
    return 0.0;
  }
  if t >= 1.0 {
    return 1.0;
  }
  let c4 = (2.0 * std::f32::consts::PI) / 2.0;
  -(2.0f32.powf(-12.0 * t) * ((t * 4.0 - 4.5) * c4).sin()) + 1.0
}

#[cfg(test)]
mod tests {
  use wm_platform::{Rect, SpringParams};

  use super::*;

  #[test]
  fn test_animation_progress() {
    let start = Instant::now();
    let duration = Duration::from_millis(100);

    let progress = animation_progress_at(
      start,
      duration,
      start + Duration::from_millis(50),
    );
    assert!((progress - 0.5).abs() < 0.1);
  }

  /// A curve time-reversed for a restore runs its original backwards:
  /// at `t` it is as far along as the original is short of the end at
  /// `1 - t`.
  #[test]
  fn time_reversed_curves_run_backwards() {
    for easing in [
      EasingFunction::CubicBezier(0.32, 0.0, 0.67, 0.0),
      EasingFunction::CubicBezier(0.42, 0.0, 1.0, 1.0),
      EasingFunction::CubicBezier(0.2, -0.5, 0.6, 1.3),
    ] {
      let reversed = easing.time_reversed();
      for t in [0.1, 0.25, 0.5, 0.8] {
        let expected = 1.0 - apply_easing(1.0 - t, &easing);
        let actual = apply_easing(t, &reversed);
        assert!(
          (actual - expected).abs() < 1e-3,
          "{easing:?} at {t}: {actual} vs {expected}"
        );
      }
    }
  }

  #[test]
  fn the_drop_indicator_moves_as_set() {
    let default = DropIndicatorAnimationConfig::default();
    assert_eq!(
      drop_indicator_motion(&default),
      DropIndicatorMotion {
        glide: Some(Glide {
          duration: Duration::from_millis(180),
          curve: GlideCurve::Bezier([0.2, 0.9, 0.3, 1.0]),
        }),
        fade_in: Duration::from_millis(120),
      }
    );

    let off = DropIndicatorAnimationConfig {
      enabled: false,
      ..default
    };
    assert_eq!(
      drop_indicator_motion(&off),
      DropIndicatorMotion {
        glide: None,
        fade_in: Duration::ZERO,
      }
    );
  }

  #[test]
  fn glides_ease_as_the_wm_would() {
    let bezier = |y2| EasingFunction::CubicBezier(0.2, 0.9, 0.3, y2);
    let spring = SpringParams {
      damping_ratio: 0.5,
      ..SpringParams::default()
    };
    for (easing, duration) in [
      (bezier(1.4), Duration::from_millis(180)),
      (EasingFunction::EaseOutSpring, Duration::from_millis(180)),
      (EasingFunction::Spring(spring), spring.duration()),
    ] {
      let glide = glide(180, &easing).expect("a glide");
      assert_eq!(glide.duration.as_millis(), duration.as_millis());

      let GlideCurve::Steps(steps) = glide.curve else {
        panic!("{easing:?} isn't given in steps");
      };
      assert!((steps[29] - apply_easing(0.5, &easing)).abs() < 1e-6);
      assert!(steps.iter().any(|&step| step > 1.0), "{easing:?}");
      assert!((steps[59] - 1.0).abs() < 1e-6, "{easing:?}");
    }

    for easing in [bezier(1.0), EasingFunction::Spring(spring)] {
      assert_eq!(glide(0, &easing), None);
    }
  }

  #[test]
  fn test_interpolate_rect() {
    let start = Rect::from_xy(0, 0, 100, 100);
    let end = Rect::from_xy(100, 100, 200, 200);

    let mid = start.interpolate(&end, 0.5);
    assert_eq!(mid.x(), 50);
    assert_eq!(mid.y(), 50);
    assert_eq!(mid.width(), 150);
    assert_eq!(mid.height(), 150);
  }
}
