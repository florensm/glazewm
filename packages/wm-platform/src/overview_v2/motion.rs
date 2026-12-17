//! Cards' poses as composition properties, which expressions turn into
//! each card's transform, clip and name, so moving a card is setting or
//! animating a few properties and the compositor does the rest.

use std::{
  cell::Cell,
  time::{Duration, Instant},
};

use windows::{
  core::{h, ComInterface, HSTRING},
  Foundation::{
    IReference,
    Numerics::{Vector2, Vector3},
    PropertyValue,
  },
  UI::Composition::{
    CompositionEasingFunction, CompositionGeometry, CompositionObject,
    CompositionPropertySet, Compositor,
    SpringScalarNaturalMotionAnimation, Visual,
  },
};

use super::layout::{view_matrix, Pose, Room};
use crate::platform_impl::{
  composition::with_composition_thread, turned_visual::to_matrix4x4,
};

/// A card's transform from its pose: `layout::card_matrix`, step by step.
const CARD_TRANSFORM: &str = "Matrix4x4.CreateTranslation(p.Origin) \
  * Matrix4x4.CreateScale(Vector3(p.Scale, p.Scale, 1)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(1, 0, 0), ToRadians(p.RotX + p.LeanX)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 1, 0), ToRadians(p.RotY + p.LeanY)) \
  * Matrix4x4.CreateTranslation(p.Center) \
  * p.View";

/// The clip's corners, in the card's own pixels: `Radius` on screen
/// whatever its scale.
const CARD_CORNER: &str =
  "Vector2(p.Radius / Max(p.Scale, 0.01), p.Radius / Max(p.Scale, 0.01))";

/// A card's name, centered under it, `p.LabelGap` below its bottom edge.
const LABEL_OFFSET: &str = "Vector3(\
  p.Center.X - this.Target.Size.X * 0.5, \
  p.Center.Y - p.Origin.Y * p.Scale + p.LabelGap, \
  0)";

/// How the lean toward the cursor springs: barely overshooting, settling
/// in about a fifth of a second.
const LEAN_DAMPING: f32 = 0.85;
const LEAN_PERIOD: Duration = Duration::from_millis(40);

/// Smallest change of lean, in degrees, worth retargeting its springs for.
const LEAN_STEP: f32 = 0.2;

/// The curve every zoom eases along: quick off the mark, settling gently.
pub(super) const ZOOM_CURVE: CubicBezier =
  CubicBezier(0.16, 1.0, 0.3, 1.0);

/// How long a motion takes, and the curve it eases along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Timing {
  pub duration: Duration,
  pub curve: CubicBezier,
}

impl Timing {
  pub fn zoom(duration_ms: u32) -> Self {
    Self {
      duration: Duration::from_millis(u64::from(duration_ms)),
      curve: ZOOM_CURVE,
    }
  }
}

/// A CSS-style cubic Bézier easing curve from (0, 0) to (1, 1) through
/// control points (`x1`, `y1`) and (`x2`, `y2`), as composition's
/// `CubicBezierEasingFunction` takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CubicBezier(pub f32, pub f32, pub f32, pub f32);

impl CubicBezier {
  /// How far along the motion is at `t`, the part of its duration gone,
  /// from 0 to 1.
  pub fn at(&self, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let CubicBezier(x1, y1, x2, y2) = *self;
    let bezier = |a: f32, b: f32, s: f32| {
      let inverse = 1.0 - s;
      3.0 * inverse * inverse * s * a
        + 3.0 * inverse * s * s * b
        + s * s * s
    };

    // The curve's `s` at `x` = `t`, by bisection: `x` rises with `s`.
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
      let middle = f32::midpoint(low, high);
      if bezier(x1, x2, middle) < t {
        low = middle;
      } else {
        high = middle;
      }
    }
    bezier(y1, y2, f32::midpoint(low, high))
  }
}

/// A card's pose as properties of a property set, which its visuals'
/// expressions read.
#[derive(Clone)]
pub(super) struct CardProps {
  props: CompositionPropertySet,

  /// Springs easing the card's lean toward the cursor about x and y,
  /// retargeted as it moves.
  lean: [SpringScalarNaturalMotionAnimation; 2],

  /// The lean last aimed at.
  leaning: Cell<(f32, f32)>,
}

impl CardProps {
  /// Its properties, and `card`, its `clip` geometry and its `label`
  /// bound to them. Must run on the composition thread.
  pub fn bind(
    compositor: &Compositor,
    card: &Visual,
    clip: &CompositionGeometry,
    label: &Visual,
  ) -> windows::core::Result<Self> {
    let props = compositor.CreatePropertySet()?;
    props.InsertVector3(h!("Center"), Vector3::default())?;
    props.InsertVector3(h!("Origin"), Vector3::default())?;
    props.InsertScalar(h!("Scale"), 1.0)?;
    props.InsertScalar(h!("RotX"), 0.0)?;
    props.InsertScalar(h!("RotY"), 0.0)?;
    props.InsertScalar(h!("LeanX"), 0.0)?;
    props.InsertScalar(h!("LeanY"), 0.0)?;
    props.InsertScalar(h!("Radius"), 0.0)?;
    props.InsertScalar(h!("LabelGap"), 0.0)?;
    props
      .InsertMatrix4x4(h!("View"), to_matrix4x4(&super::math::IDENTITY))?;

    let bind = |target: &CompositionObject,
                property: &HSTRING,
                expression: &str| {
      let animation = compositor.CreateExpressionAnimationWithExpression(
        &HSTRING::from(expression),
      )?;
      animation.SetReferenceParameter(h!("p"), &props)?;
      target.StartAnimation(property, &animation)
    };
    bind(&card.cast()?, h!("TransformMatrix"), CARD_TRANSFORM)?;
    bind(&clip.cast()?, h!("CornerRadius"), CARD_CORNER)?;
    bind(&label.cast()?, h!("Offset"), LABEL_OFFSET)?;

    let spring = || -> windows::core::Result<_> {
      let spring = compositor.CreateSpringScalarAnimation()?;
      spring.SetDampingRatio(LEAN_DAMPING)?;
      spring.SetPeriod(LEAN_PERIOD.into())?;
      Ok(spring)
    };

    Ok(Self {
      props,
      lean: [spring()?, spring()?],
      leaning: Cell::new((0.0, 0.0)),
    })
  }

  /// Sizes it for `room`'s cards and view.
  pub fn set_room(&self, room: &Room) -> windows::core::Result<()> {
    self.props.InsertVector3(
      h!("Origin"),
      Vector3 {
        X: -room.card.0 / 2.0,
        Y: -room.card.1 / 2.0,
        Z: 0.0,
      },
    )?;
    self
      .props
      .InsertMatrix4x4(h!("View"), to_matrix4x4(&view_matrix(room)))
  }

  /// Leans the card `about_x` and `about_y` degrees, springing there from
  /// where it leans now. Skips changes too small to see.
  pub fn lean_to(&self, about_x: f32, about_y: f32) -> crate::Result<()> {
    let (x, y) = self.leaning.get();
    if (x - about_x).abs() < LEAN_STEP && (y - about_y).abs() < LEAN_STEP {
      return Ok(());
    }
    self.leaning.set((about_x, about_y));

    for (spring, (name, value)) in self
      .lean
      .iter()
      .zip([(h!("LeanX"), about_x), (h!("LeanY"), about_y)])
    {
      let target: IReference<f32> =
        PropertyValue::CreateSingle(value)?.cast()?;
      spring.SetFinalValue(&target)?;
      self.props.StartAnimation(name, spring)?;
    }
    Ok(())
  }

  /// Stands the card straight at once.
  pub fn unlean(&self) -> crate::Result<()> {
    self.leaning.set((0.0, 0.0));
    for name in [h!("LeanX"), h!("LeanY")] {
      self.props.StopAnimation(name)?;
      self.props.InsertScalar(name, 0.0)?;
    }
    Ok(())
  }
}

/// Where a card goes: its pose, its corners' radius and its name's gap
/// below it (both in screen pixels), and its name's opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CardTarget {
  pub pose: Pose,
  pub radius: f32,
  pub label_gap: f32,
  pub label_opacity: f32,
}

/// What of a card moves: its properties, its visual and its name's.
#[derive(Clone)]
pub(super) struct CardHandles {
  pub props: CardProps,
  pub card: Visual,
  pub label: Visual,
}

/// Cards moving to their targets, and visuals fading, together; from
/// where each is now, or from a start given.
#[derive(Default)]
pub(super) struct Motion {
  cards: Vec<(CardHandles, Option<CardTarget>, CardTarget)>,
  fades: Vec<(Visual, Option<f32>, f32)>,
}

impl Motion {
  /// Moves a card to `target`, from `from` if given.
  pub fn card(
    &mut self,
    handles: CardHandles,
    from: Option<CardTarget>,
    target: CardTarget,
  ) {
    self.cards.push((handles, from, target));
  }

  /// Fades `visual` to `opacity`, from `from` if given.
  pub fn fade(&mut self, visual: Visual, from: Option<f32>, opacity: f32) {
    self.fades.push((visual, from, opacity));
  }

  /// Puts everything where it goes at once.
  pub fn jump(self) -> crate::Result<()> {
    for (handles, _, target) in &self.cards {
      let props = &handles.props.props;
      for (name, value) in scalars(target) {
        let name = HSTRING::from(name);
        props.StopAnimation(&name)?;
        props.InsertScalar(&name, value)?;
      }
      props.StopAnimation(h!("Center"))?;
      props.InsertVector3(h!("Center"), center(&target.pose))?;
      for (visual, opacity) in opacities(handles, target) {
        visual.StopAnimation(h!("Opacity"))?;
        visual.SetOpacity(opacity)?;
      }
    }
    for (visual, _, opacity) in &self.fades {
      visual.StopAnimation(h!("Opacity"))?;
      visual.SetOpacity(*opacity)?;
    }
    Ok(())
  }

  /// Animates everything to where it goes along `timing`, from where it
  /// is now, mid-motion or not; at once if it takes no time.
  pub fn run(self, timing: Timing) -> crate::Result<()> {
    if timing.duration.is_zero() {
      return self.jump();
    }

    with_composition_thread(move |compositor, _| {
      let CubicBezier(x1, y1, x2, y2) = timing.curve;
      let easing: CompositionEasingFunction = compositor
        .CreateCubicBezierEasingFunction(
          Vector2 { X: x1, Y: y1 },
          Vector2 { X: x2, Y: y2 },
        )?
        .cast()?;

      // Without a start, a key frame animation starts from the value the
      // property has when it starts.
      let scalar = |target: &CompositionObject,
                    name: &HSTRING,
                    from: Option<f32>,
                    value: f32|
       -> windows::core::Result<()> {
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        if let Some(from) = from {
          animation.InsertKeyFrame(0.0, from)?;
        }
        animation.InsertKeyFrameWithEasingFunction(1.0, value, &easing)?;
        animation.SetDuration(timing.duration.into())?;
        target.StartAnimation(name, &animation)
      };

      for (handles, from, target) in &self.cards {
        let props: CompositionObject = handles.props.props.cast()?;
        let starts = from.as_ref().map(scalars);
        for (index, (name, value)) in
          scalars(target).into_iter().enumerate()
        {
          let start = starts.map(|starts| starts[index].1);
          scalar(&props, &HSTRING::from(name), start, value)?;
        }

        let glide = compositor.CreateVector3KeyFrameAnimation()?;
        if let Some(from) = from {
          glide.InsertKeyFrame(0.0, center(&from.pose))?;
        }
        glide.InsertKeyFrameWithEasingFunction(
          1.0,
          center(&target.pose),
          &easing,
        )?;
        glide.SetDuration(timing.duration.into())?;
        props.StartAnimation(h!("Center"), &glide)?;

        let starts = from.as_ref().map(|from| opacities(handles, from));
        for (index, (visual, opacity)) in
          opacities(handles, target).into_iter().enumerate()
        {
          let start = starts.map(|starts| starts[index].1);
          scalar(&visual.cast()?, h!("Opacity"), start, opacity)?;
        }
      }
      for (visual, from, opacity) in &self.fades {
        scalar(&visual.cast()?, h!("Opacity"), *from, *opacity)?;
      }
      Ok(())
    })
  }
}

/// A target's scalar properties, by name.
fn scalars(target: &CardTarget) -> [(&'static str, f32); 5] {
  [
    ("Scale", target.pose.scale),
    ("RotX", target.pose.rot_x),
    ("RotY", target.pose.rot_y),
    ("Radius", target.radius),
    ("LabelGap", target.label_gap),
  ]
}

fn center(pose: &Pose) -> Vector3 {
  Vector3 {
    X: pose.x,
    Y: pose.y,
    Z: pose.z,
  }
}

/// The card's and its name's opacity at `target`.
fn opacities<'a>(
  handles: &'a CardHandles,
  target: &CardTarget,
) -> [(&'a Visual, f32); 2] {
  [
    (&handles.card, target.pose.opacity),
    (&handles.label, target.pose.opacity * target.label_opacity),
  ]
}

/// `Vector2` of a size in pixels.
pub(super) fn size(width: f32, height: f32) -> Vector2 {
  Vector2 {
    X: width,
    Y: height,
  }
}

/// Where a card is along its last motion, mirrored for what composition
/// can't move itself (the DWM thumbnails of the first moments of an open).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Track {
  from: Pose,
  to: Pose,
  start: Instant,
  timing: Timing,
}

impl Track {
  /// Resting at `pose`.
  pub fn at_rest(pose: Pose) -> Self {
    Self {
      from: pose,
      to: pose,
      start: Instant::now(),
      timing: Timing::zoom(0),
    }
  }

  /// From `from` to `to` along `timing`, starting now.
  pub fn new(from: Pose, to: Pose, timing: Timing) -> Self {
    Self {
      from,
      to,
      start: Instant::now(),
      timing,
    }
  }

  /// The pose at `now`.
  pub fn pose(&self, now: Instant) -> Pose {
    let duration = self.timing.duration.as_secs_f32();
    if duration <= 0.0 {
      return self.to;
    }
    let gone = now.saturating_duration_since(self.start).as_secs_f32();
    let t = self.timing.curve.at(gone / duration);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let (from, to) = (&self.from, &self.to);
    Pose {
      x: lerp(from.x, to.x),
      y: lerp(from.y, to.y),
      z: lerp(from.z, to.z),
      scale: lerp(from.scale, to.scale),
      rot_x: lerp(from.rot_x, to.rot_x),
      rot_y: lerp(from.rot_y, to.rot_y),
      opacity: lerp(from.opacity, to.opacity),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::{CubicBezier, Timing, Track, ZOOM_CURVE};
  use crate::overview_v2::layout::Pose;

  #[test]
  fn curves_run_from_start_to_end() {
    for curve in [ZOOM_CURVE, CubicBezier(0.42, 0.0, 0.58, 1.0)] {
      assert!(curve.at(0.0).abs() < 1e-3);
      assert!((curve.at(1.0) - 1.0).abs() < 1e-3);
      // Never backwards.
      let mut last = 0.0;
      for step in 0_u8..=20 {
        let now = curve.at(f32::from(step) / 20.0);
        assert!(now >= last - 1e-4);
        last = now;
      }
    }
  }

  #[test]
  fn linear_control_points_make_a_line() {
    let linear = CubicBezier(0.25, 0.25, 0.75, 0.75);
    for t in [0.1, 0.3, 0.5, 0.8] {
      assert!((linear.at(t) - t).abs() < 1e-3, "{t}");
    }
  }

  #[test]
  fn the_zoom_curve_gets_most_of_the_way_early() {
    assert!(ZOOM_CURVE.at(0.3) > 0.7);
  }

  #[test]
  fn a_track_goes_from_its_start_to_its_end() {
    let (from, to) =
      (Pose::real((100.0, 100.0)), Pose::flat((0.0, 0.0), 0.5));
    let track = Track::new(from, to, Timing::zoom(400));
    let start = track.pose(track.start);
    assert!(
      (start.x - from.x).abs() < 1e-3 && (start.scale - 1.0).abs() < 1e-3
    );
    let end = track.pose(track.start + Duration::from_millis(400));
    assert!((end.x - to.x).abs() < 1e-3 && (end.scale - 0.5).abs() < 1e-3);
    assert_eq!(Track::at_rest(to).pose(Instant::now()), to);
  }
}
