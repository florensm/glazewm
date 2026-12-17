//! Cards' poses as composition properties, which expressions turn into
//! each card's transform, clip and name, so moving a card is setting or
//! animating a few properties and the compositor does the rest.

use std::time::Duration;

use windows::{
  core::{h, ComInterface, HSTRING},
  Foundation::Numerics::{Vector2, Vector3},
  UI::Composition::{
    CompositionEasingFunction, CompositionGeometry, CompositionObject,
    CompositionPropertySet, Compositor, Visual,
  },
};

use super::layout::{view_matrix, Pose, Room};
use crate::platform_impl::{
  composition::with_composition_thread, turned_visual::to_matrix4x4,
};

/// A card's transform from its pose: `layout::card_matrix`, step by step.
const CARD_TRANSFORM: &str = "Matrix4x4.CreateTranslation(p.Origin) \
  * Matrix4x4.CreateScale(Vector3(p.Scale, p.Scale, 1)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(1, 0, 0), ToRadians(p.RotX)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 1, 0), ToRadians(p.RotY)) \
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

/// A card's pose as properties of a property set, which its visuals'
/// expressions read.
#[derive(Clone)]
pub(super) struct CardProps(CompositionPropertySet);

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

    Ok(Self(props))
  }

  /// Sizes it for `room`'s cards and view.
  pub fn set_room(&self, room: &Room) -> windows::core::Result<()> {
    self.0.InsertVector3(
      h!("Origin"),
      Vector3 {
        X: -room.card.0 / 2.0,
        Y: -room.card.1 / 2.0,
        Z: 0.0,
      },
    )?;
    self
      .0
      .InsertMatrix4x4(h!("View"), to_matrix4x4(&view_matrix(room)))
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
      let props = &handles.props.0;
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
        let props: CompositionObject = handles.props.0.cast()?;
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
