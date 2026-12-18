//! A damped spring easing motions from 0 to 1, shared by the WM's
//! animations and the overview's.

use std::{fmt, str::FromStr};

/// A damped spring from 0 to 1, of unit mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {
  /// 1 settles as fast as possible without overshooting; less bounces,
  /// more creeps in.
  pub damping_ratio: f32,

  pub stiffness: f32,

  /// How close to the target, as a fraction of the way, counts as there.
  pub epsilon: f32,

  /// Speed at the start, in progress per second: nonzero for a movement
  /// that takes over from one still under way.
  pub initial_velocity: f32,
}

impl Default for SpringParams {
  fn default() -> Self {
    Self {
      damping_ratio: 1.,
      stiffness: 800.,
      epsilon: 0.0001,
      initial_velocity: 0.,
    }
  }
}

/// Longest a spring is let run, for ones that never settle.
const MAX_SPRING_SECS: f64 = 10.;

impl SpringParams {
  /// Decay rate and natural frequency.
  fn rates(&self) -> (f64, f64) {
    let stiffness = f64::from(self.stiffness.max(0.));
    let omega = stiffness.sqrt();
    (f64::from(self.damping_ratio.max(0.)) * omega, omega)
  }

  /// Progress `secs` in, from 0 toward 1.
  #[must_use]
  #[allow(clippy::cast_possible_truncation)]
  pub fn value_at(&self, secs: f32) -> f32 {
    let t = f64::from(secs.max(0.));
    let (beta, omega) = self.rates();
    let (x0, v0) = (-1., f64::from(self.initial_velocity));
    let envelope = (-beta * t).exp();

    let offset = if (beta - omega).abs() <= 1e-6 * omega.max(1.) {
      envelope * (x0 + (beta * x0 + v0) * t)
    } else if beta < omega {
      let omega1 = (omega * omega - beta * beta).sqrt();
      envelope
        * (x0 * (omega1 * t).cos()
          + (beta * x0 + v0) / omega1 * (omega1 * t).sin())
    } else {
      // As two decaying exponentials, which unlike the hyperbolic form
      // can't overflow.
      let omega2 = (beta * beta - omega * omega).sqrt();
      let (slow, fast) = (omega2 - beta, -omega2 - beta);
      let c1 = (v0 - fast * x0) / (slow - fast);
      c1 * (slow * t).exp() + (x0 - c1) * (fast * t).exp()
    };

    (1. + offset) as f32
  }

  /// How long it takes to come within `epsilon` of 1 for good.
  #[must_use]
  pub fn duration(&self) -> std::time::Duration {
    let (beta, omega) = self.rates();
    let (x0, v0) = (-1_f64, f64::from(self.initial_velocity));
    let epsilon = f64::from(self.epsilon.max(1e-9));

    let secs = if beta <= 0. {
      MAX_SPRING_SECS
    } else if beta <= omega {
      // The offset is at most the decaying envelope times
      // `|x0| + |beta * x0 + v0| * min(t, 1 / omega1)`, whose root is
      // found in a few steps since it grows only logarithmically.
      let drift = (beta * x0 + v0).abs();
      let reach = if beta < omega {
        1. / (omega * omega - beta * beta).sqrt()
      } else {
        f64::INFINITY
      };

      (0..8).fold((1. / epsilon).ln() / beta, |secs, _| {
        ((x0.abs() + drift * secs.clamp(0., reach)) / epsilon).ln() / beta
      })
    } else {
      let omega2 = (beta * beta - omega * omega).sqrt();
      let (slow, fast) = (omega2 - beta, -omega2 - beta);
      let c1 = (v0 - fast * x0) / (slow - fast);
      let amplitude = (c1.abs() + (x0 - c1).abs()).max(1.);
      (amplitude / epsilon).ln() / -slow
    };

    // `Duration` panics on NaN, which a spring's odd parameters could
    // still give.
    std::time::Duration::try_from_secs_f64(secs.clamp(0., MAX_SPRING_SECS))
      .unwrap_or(std::time::Duration::from_secs_f64(MAX_SPRING_SECS))
  }

  /// Whether it goes past 1 before settling.
  #[must_use]
  pub fn can_overshoot(&self) -> bool {
    let (beta, omega) = self.rates();
    let v0 = f64::from(self.initial_velocity);

    // Overdamped and critically damped springs cross over only when they
    // start out faster than their quickest decay.
    beta < omega * (1. - 1e-6)
      || v0 > beta + (beta * beta - omega * omega).max(0.).sqrt()
  }
}

impl fmt::Display for SpringParams {
  /// As `FromStr` reads it back, its starting speed left out.
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(
      f,
      "spring({}, {}, {})",
      self.damping_ratio, self.stiffness, self.epsilon
    )
  }
}

impl FromStr for SpringParams {
  type Err = String;

  /// Parses `spring`, or `spring(damping_ratio, stiffness, epsilon)`,
  /// whose arguments may also be named (e.g. `spring(stiffness=600)`),
  /// the rest defaulting.
  fn from_str(value: &str) -> Result<Self, String> {
    if value == "spring" {
      return Ok(Self::default());
    }

    let inner = value
      .strip_prefix("spring(")
      .and_then(|rest| rest.strip_suffix(')'))
      .ok_or_else(|| format!("invalid spring '{value}'"))?;

    let mut spring = SpringParams::default();
    let names = ["damping_ratio", "stiffness", "epsilon"];

    for (index, argument) in inner
      .split(',')
      .map(str::trim)
      .filter(|argument| !argument.is_empty())
      .enumerate()
    {
      let (name, number) = match argument.split_once('=') {
        Some((name, number)) => (name.trim(), number.trim()),
        None => (
          *names.get(index).ok_or_else(|| {
            "spring takes at most 3 arguments".to_string()
          })?,
          argument,
        ),
      };

      let number = number
        .parse::<f32>()
        .ok()
        .filter(|number| number.is_finite() && *number >= 0.)
        .ok_or_else(|| {
          format!("spring argument '{name}' is not a valid number")
        })?;

      match name {
        "damping_ratio" => spring.damping_ratio = number,
        "stiffness" if number > 0. => spring.stiffness = number,
        "stiffness" => {
          return Err("spring stiffness must be above 0".into())
        }
        // A fraction of the way, not pixels.
        "epsilon" if number > 0. && number < 1. => spring.epsilon = number,
        "epsilon" => {
          return Err("spring epsilon must be between 0 and 1".into());
        }
        _ => return Err(format!("unknown spring argument '{name}'")),
      }
    }

    Ok(spring)
  }
}
