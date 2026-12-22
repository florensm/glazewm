//! Cards' poses as composition properties, which expressions turn into
//! each card's transform, clip and name, so moving a card is setting or
//! animating a few properties and the compositor does the rest.

use std::{
  sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
  },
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
    AnimationDelayBehavior, CompositionEasingFunction, CompositionObject,
    CompositionPropertySet, Compositor, KeyFrameAnimation,
    ScalarKeyFrameAnimation, SpringScalarNaturalMotionAnimation,
    Vector3KeyFrameAnimation, Visual,
  },
};

use super::{
  layout::{view_matrix, Pose, Room, STRIPS},
  style::{OverviewCurve, OverviewEasing, OverviewLabelPosition},
};
use crate::{
  platform_impl::{
    composition::with_composition_thread, turned_visual::to_matrix4x4,
  },
  SpringParams,
};

/// A card's transform from its pose after its first step, putting its
/// middle at the origin: `layout::card_matrix`, step by step.
const CARD_POSE: &str = "Matrix4x4.CreateScale(Vector3(p.Scale, p.Scale, 1)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 0, 1), ToRadians(p.Roll)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(1, 0, 0), ToRadians(p.RotX + p.LeanX)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 1, 0), ToRadians(p.RotY + p.LeanY)) \
  * Matrix4x4.CreateTranslation(p.Center) \
  * Matrix4x4.CreateTranslation(Vector3(0, 0, 0) - p.Pivot) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 1, 0), ToRadians(p.Orbit)) \
  * Matrix4x4.CreateTranslation(p.Pivot) \
  * p.View";

/// A card's content (its windows, in its workspace's own pixels) onto
/// the card: fitted to it at `Real` 0, as on the real screen at 1.
const CONTENT_FIT: &str = "Matrix4x4.CreateScale(Vector3(\
      p.FitScale + (1 - p.FitScale) * p.Real, \
      p.FitScale + (1 - p.FitScale) * p.Real, 1)) \
  * Matrix4x4.CreateTranslation(Vector3(\
      p.FitOffset.X + (p.RealOffset.X - p.FitOffset.X) * p.Real, \
      p.FitOffset.Y + (p.RealOffset.Y - p.FitOffset.Y) * p.Real, 0))";

/// How far a bent card's strip reaches under a neighbour, `Seam` screen
/// pixels whatever the card's scale.
const STRIP_SEAM: &str = "-Seam / Max(p.Scale, 0.01)";

/// The clip's corners, in the card's own pixels: `Radius` on screen
/// whatever its scale.
const CARD_CORNER: &str = "Vector2(p.Radius / Max(p.Scale, 0.01), \
  p.Radius / Max(p.Scale, 0.01))";

/// A card's name, centered across the card at its own size, `p.LabelGap`
/// from the bottom edge (`p.LabelEdge` 1) or the top one (-1), hanging
/// down from it (`p.LabelDown` 1) or standing up (0), turning with the
/// card.
const LABEL_PLACE: &str = "Matrix4x4.CreateTranslation(Vector3(this.Target.Size.X * -0.5, \
      p.LabelDown * p.LabelGap - (1 - p.LabelDown) * (p.LabelGap + this.Target.Size.Y), 0)) \
  * Matrix4x4.CreateScale(Vector3(1 / Max(p.Scale, 0.01), 1 / Max(p.Scale, 0.01), 1)) \
  * Matrix4x4.CreateTranslation(Vector3(0, -p.Origin.Y * p.LabelEdge, 0))";

/// The outline's and shadow's lengths, in the card's own pixels: screen
/// pixels whatever its scale.
pub(super) const PER_SCALE: &str = "(1 / Max(p.Scale, 0.01))";

/// Strip `k` of a bent card's `n`, in the card's own pixels: shrunk to
/// the chord between its ends on the arc, turned about the vertical alone
/// and moved onto that chord, so neighbours meet edge to edge. Mirrors
/// `layout::strip_place`, with the card's width `-2 * p.Origin.X`, its arc
/// `ToRadians(p.Bend)`, and the strip's middle `k` widths from the card's.
const STRIP_PLACE: &str = "Matrix4x4.CreateTranslation(Vector3(p.Origin.X / n, 0, 0)) \
  * Matrix4x4.CreateScale(Vector3(\
      Abs(ToRadians(p.Bend)) < 0.00001 \
        ? 1 \
        : Sin(ToRadians(p.Bend) / (2 * n)) / (ToRadians(p.Bend) / (2 * n)), \
      1, 1)) \
  * Matrix4x4.CreateFromAxisAngle(Vector3(0, 1, 0), -ToRadians(p.Bend) * k) \
  * Matrix4x4.CreateTranslation(Vector3(\
      -p.Origin.X + (Abs(ToRadians(p.Bend)) < 0.00001 \
        ? -2 * p.Origin.X * k \
        : -2 * p.Origin.X * Cos(ToRadians(p.Bend) / (2 * n)) \
          * Sin(ToRadians(p.Bend) * k) / ToRadians(p.Bend)), \
      0, \
      (Abs(ToRadians(p.Bend)) < 0.00001 \
        ? 0 \
        : -2 * p.Origin.X * (1 - Cos(ToRadians(p.Bend) / (2 * n)) \
          * Cos(ToRadians(p.Bend) * k)) / ToRadians(p.Bend))))";

/// How the lean toward the cursor springs: barely overshooting, settling
/// in about a fifth of a second.
const LEAN_SPRING: SpringFeel = SpringFeel {
  damping: 0.85,
  period: Duration::from_millis(40),
};

/// Smallest change of lean, in degrees, worth retargeting its springs for.
const LEAN_STEP: f32 = 0.2;

/// How a card dims while another is selected, and back: without
/// overshoot, in about a sixth of a second.
const SHADE_SPRING: SpringFeel = SpringFeel {
  damping: 1.0,
  period: Duration::from_millis(30),
};

/// How long a motion takes, and the curve it eases along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Timing {
  pub duration: Duration,
  pub curve: Curve,
}

impl Timing {
  /// `duration_ms` long, along `easing`; a spring takes as long as it
  /// takes to settle, unless `duration_ms` is 0.
  pub fn new(duration_ms: u32, easing: OverviewEasing) -> Self {
    let duration = Duration::from_millis(u64::from(duration_ms));
    match easing.curve() {
      OverviewCurve::Bezier([x1, y1, x2, y2]) => Self {
        duration,
        curve: Curve::Bezier(CubicBezier(x1, y1, x2, y2)),
      },
      OverviewCurve::Spring(spring) => Self {
        duration: if duration.is_zero() {
          duration
        } else {
          spring.duration()
        },
        curve: Curve::Spring(spring),
      },
    }
  }

  /// Taking no time.
  pub fn instant() -> Self {
    Self::new(0, OverviewEasing::default())
  }

  /// How far along the motion is at `t`, the part of its duration gone;
  /// a spring can go past 1 on the way.
  pub fn at(&self, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match self.curve {
      Curve::Bezier(bezier) => bezier.at(t),
      // Settled within its epsilon by its end, so it ends on 1 exactly.
      Curve::Spring(_) if t >= 1.0 => 1.0,
      Curve::Spring(spring) => {
        spring.value_at(t * self.duration.as_secs_f32())
      }
    }
  }

  /// Where a spring is at each of its key frames, as (the part of its
  /// duration gone, how far along); `None` for a Bézier curve, which
  /// composition draws itself.
  fn spring_keys(&self) -> Option<Vec<(f32, f32)>> {
    let Curve::Spring(_) = self.curve else {
      return None;
    };
    Some(
      (1..=SPRING_KEYS)
        .map(|step| {
          let t = f32::from(step) / f32::from(SPRING_KEYS);
          (t, self.at(t))
        })
        .collect(),
    )
  }
}

/// Key frames a spring motion is drawn with, straight lines between them.
const SPRING_KEYS: u16 = 40;

/// The curve a motion eases along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Curve {
  Bezier(CubicBezier),
  Spring(SpringParams),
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

  /// The card's lean toward the cursor about x and y, retargeted as it
  /// moves.
  lean: Arc<[Spring; 2]>,

  /// How far it dims while another card is selected.
  shade: Arc<Spring>,

  /// How far it dims while a search finds nothing on it.
  empty: Arc<Spring>,

  /// How far its outline shows, as it is selected.
  outline: Arc<Spring>,
}

impl CardProps {
  /// Its properties, and `card` and its `label` bound to them. Must run
  /// on the composition thread.
  pub fn bind(
    compositor: &Compositor,
    card: &Visual,
    label: &Visual,
  ) -> windows::core::Result<Self> {
    let props = compositor.CreatePropertySet()?;
    props.InsertVector3(h!("Center"), Vector3::default())?;
    props.InsertVector3(h!("Origin"), Vector3::default())?;
    props.InsertScalar(h!("Scale"), 1.0)?;
    props.InsertScalar(h!("Roll"), 0.0)?;
    props.InsertScalar(h!("RotX"), 0.0)?;
    props.InsertScalar(h!("RotY"), 0.0)?;
    props.InsertScalar(h!("Orbit"), 0.0)?;
    props.InsertScalar(h!("Bend"), 0.0)?;
    props.InsertVector3(h!("Pivot"), Vector3::default())?;
    props.InsertScalar(h!("Radius"), 0.0)?;
    props.InsertScalar(h!("LabelGap"), 0.0)?;
    props.InsertScalar(h!("LabelEdge"), 1.0)?;
    props.InsertScalar(h!("LabelDown"), 1.0)?;
    props.InsertScalar(h!("OutlineWidth"), 0.0)?;
    props.InsertScalar(h!("ShadowBlur"), 0.0)?;
    props.InsertVector2(h!("ShadowOffset"), Vector2::default())?;
    props.InsertScalar(h!("Real"), 0.0)?;
    props.InsertScalar(h!("FitScale"), 1.0)?;
    props.InsertVector2(h!("FitOffset"), Vector2::default())?;
    props.InsertVector2(h!("RealOffset"), Vector2::default())?;
    props
      .InsertMatrix4x4(h!("View"), to_matrix4x4(&super::math::IDENTITY))?;

    // Expressions check that every property they read exists, so the
    // springs' properties go in first.
    let lean = [
      Spring::bind(compositor, &props, "LeanX", LEAN_SPRING, LEAN_STEP)?,
      Spring::bind(compositor, &props, "LeanY", LEAN_SPRING, LEAN_STEP)?,
    ];
    let shade =
      Spring::bind(compositor, &props, "Shade", SHADE_SPRING, 0.01)?;
    let empty =
      Spring::bind(compositor, &props, "Empty", SHADE_SPRING, 0.01)?;
    let outline =
      Spring::bind(compositor, &props, "Outline", SHADE_SPRING, 0.01)?;

    let bind = |target: &CompositionObject,
                property: &HSTRING,
                expression: &str| {
      let animation = compositor.CreateExpressionAnimationWithExpression(
        &HSTRING::from(expression),
      )?;
      animation.SetReferenceParameter(h!("p"), &props)?;
      target.StartAnimation(property, &animation)
    };
    bind(
      &card.cast()?,
      h!("TransformMatrix"),
      &format!("Matrix4x4.CreateTranslation(p.Origin) * {CARD_POSE}"),
    )?;
    bind(
      &label.cast()?,
      h!("TransformMatrix"),
      &format!("{LABEL_PLACE} * {CARD_POSE}"),
    )?;
    Ok(Self {
      props,
      lean: Arc::new(lean),
      shade: Arc::new(shade),
      empty: Arc::new(empty),
      outline: Arc::new(outline),
    })
  }

  /// Dims `shade` by the card's `Shade`, or its `Empty` if darker. Must
  /// run on the composition thread.
  pub fn bind_shade(
    &self,
    compositor: &Compositor,
    shade: &CompositionObject,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      h!("Max(p.Shade, p.Empty * (1 - p.Real))"),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    shade.StartAnimation(h!("Opacity"), &animation)
  }

  /// Draws an outline `OutlineWidth` screen pixels wide just inside the
  /// card's rounded edge: `visual` holding `shape`, a stroke of
  /// `geometry`, showing by the card's `Outline`. Must run on the
  /// composition thread.
  pub fn bind_outline(
    &self,
    compositor: &Compositor,
    visual: &CompositionObject,
    shape: &CompositionObject,
    geometry: &CompositionObject,
  ) -> windows::core::Result<()> {
    let width = format!("(p.OutlineWidth * {PER_SCALE})");
    let bind = |target: &CompositionObject,
                property: &HSTRING,
                expression: &str| {
      let animation = compositor.CreateExpressionAnimationWithExpression(
        &HSTRING::from(expression),
      )?;
      animation.SetReferenceParameter(h!("p"), &self.props)?;
      target.StartAnimation(property, &animation)
    };
    bind(visual, h!("Opacity"), "p.Outline")?;
    bind(shape, h!("StrokeThickness"), &width)?;
    bind(
      geometry,
      h!("Offset"),
      &format!("Vector2({width} / 2, {width} / 2)"),
    )?;
    bind(
      geometry,
      h!("Size"),
      &format!(
        "Vector2(Max(-2 * p.Origin.X - {width}, 0), \
         Max(-2 * p.Origin.Y - {width}, 0))"
      ),
    )?;
    bind(
      geometry,
      h!("CornerRadius"),
      &format!(
        "Vector2(1, 1) * Max(p.Radius * {PER_SCALE} - {width} / 2, 0)"
      ),
    )
  }

  /// Casts `shadow`, `blur` and `offset` screen pixels whatever the
  /// card's scale, its mask's corners, of `mask_radius` pixels, rounded
  /// as the card's. Must run on the composition thread.
  pub fn bind_shadow(
    &self,
    compositor: &Compositor,
    shadow: &CompositionObject,
    mask: &CompositionObject,
    mask_radius: f32,
  ) -> windows::core::Result<()> {
    let bind = |target: &CompositionObject,
                property: &HSTRING,
                expression: &str|
     -> windows::core::Result<()> {
      let animation = compositor.CreateExpressionAnimationWithExpression(
        &HSTRING::from(expression),
      )?;
      animation.SetReferenceParameter(h!("p"), &self.props)?;
      target.StartAnimation(property, &animation)
    };
    bind(
      shadow,
      h!("BlurRadius"),
      &format!("p.ShadowBlur * {PER_SCALE}"),
    )?;
    bind(
      shadow,
      h!("Offset"),
      &format!(
        "Vector3(p.ShadowOffset.X, p.ShadowOffset.Y, 0) * {PER_SCALE}"
      ),
    )?;
    let corner =
      format!("p.Radius * {PER_SCALE} / {}", mask_radius.max(1.0));
    for side in ["Left", "Top", "Right", "Bottom"] {
      bind(mask, &HSTRING::from(format!("{side}InsetScale")), &corner)?;
    }
    Ok(())
  }

  /// Sets its shadow's spread and fall, in screen pixels.
  pub fn set_shadow(
    &self,
    blur: f32,
    offset: (f32, f32),
  ) -> windows::core::Result<()> {
    self.props.InsertScalar(h!("ShadowBlur"), blur)?;
    self.props.InsertVector2(
      h!("ShadowOffset"),
      Vector2 {
        X: offset.0,
        Y: offset.1,
      },
    )
  }

  /// Sets its outline's width, in screen pixels.
  pub fn set_outline_width(
    &self,
    width: f32,
  ) -> windows::core::Result<()> {
    self.props.InsertScalar(h!("OutlineWidth"), width)
  }

  /// Shows its outline, as while selected, or takes it away.
  pub fn set_outlined(&self, is_outlined: bool) -> crate::Result<()> {
    self.outline.aim(if is_outlined { 1.0 } else { 0.0 })
  }

  /// Dims the card, as while another is selected, or brings it back.
  pub fn set_shade(&self, shade: f32) -> crate::Result<()> {
    self.shade.aim(shade.clamp(0.0, 1.0))
  }

  /// Dims the card by `dim`, as while a search finds nothing on it.
  pub fn set_empty(&self, dim: f32) -> crate::Result<()> {
    self.empty.aim(dim.clamp(0.0, 1.0))
  }

  /// Places a strip of a bent card by its pose, the strip's middle `k`
  /// card widths from the card's. Must run on the composition thread.
  pub fn bind_strip(
    &self,
    compositor: &Compositor,
    strip: &Visual,
    k: f32,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(STRIP_PLACE),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    animation.SetScalarParameter(h!("k"), k)?;
    #[allow(clippy::cast_precision_loss)]
    animation.SetScalarParameter(h!("n"), STRIPS as f32)?;
    strip.StartAnimation(h!("TransformMatrix"), &animation)
  }

  /// Has a strip's `clip` reach under its neighbours, `seam` screen pixels
  /// on each side with one. Must run on the composition thread.
  pub fn bind_seams(
    &self,
    compositor: &Compositor,
    clip: &CompositionObject,
    seam: f32,
    sides: [bool; 2],
  ) -> windows::core::Result<()> {
    for (side, has_neighbour) in
      ["LeftInset", "RightInset"].into_iter().zip(sides)
    {
      if !has_neighbour {
        continue;
      }
      let animation = compositor.CreateExpressionAnimationWithExpression(
        &HSTRING::from(STRIP_SEAM),
      )?;
      animation.SetReferenceParameter(h!("p"), &self.props)?;
      animation.SetScalarParameter(h!("Seam"), seam)?;
      clip.StartAnimation(&HSTRING::from(side), &animation)?;
    }
    Ok(())
  }

  /// Rounds `clip`'s corners by the card's `Radius` on screen. Must run on
  /// the composition thread.
  pub fn bind_corner(
    &self,
    compositor: &Compositor,
    clip: &CompositionObject,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(CARD_CORNER),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    clip.StartAnimation(h!("CornerRadius"), &animation)
  }

  /// Binds `target`'s `property` to `expression`, which reads the card's
  /// properties as `p` and `window`'s, one of its windows', as `s`. Must
  /// run on the composition thread.
  pub fn bind_window(
    &self,
    compositor: &Compositor,
    target: &CompositionObject,
    property: &str,
    expression: &str,
    window: &CompositionPropertySet,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(expression),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    animation.SetReferenceParameter(h!("s"), window)?;
    target.StartAnimation(&HSTRING::from(property), &animation)
  }

  /// `bind_window`, for an `expression` that also reads `ready`, a
  /// capture's, as `f`.
  pub fn bind_window_ready(
    &self,
    compositor: &Compositor,
    target: &CompositionObject,
    property: &str,
    expression: &str,
    window: &CompositionPropertySet,
    ready: &CompositionPropertySet,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(expression),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    animation.SetReferenceParameter(h!("s"), window)?;
    animation.SetReferenceParameter(h!("f"), ready)?;
    target.StartAnimation(&HSTRING::from(property), &animation)
  }

  /// Maps a card's `content` onto it as `CONTENT_FIT` says. Must run on
  /// the composition thread.
  pub fn bind_content(
    &self,
    compositor: &Compositor,
    content: &CompositionObject,
  ) -> windows::core::Result<()> {
    let animation = compositor.CreateExpressionAnimationWithExpression(
      &HSTRING::from(CONTENT_FIT),
    )?;
    animation.SetReferenceParameter(h!("p"), &self.props)?;
    content.StartAnimation(h!("TransformMatrix"), &animation)
  }

  /// Fits the content onto the card at `scale`, its top-left at `offset`;
  /// at full size, its top-left goes to `real_offset`.
  pub fn set_fit(
    &self,
    scale: f32,
    offset: (f32, f32),
    real_offset: (f32, f32),
  ) -> windows::core::Result<()> {
    let vector = |(x, y): (f32, f32)| Vector2 { X: x, Y: y };
    self.props.InsertScalar(h!("FitScale"), scale)?;
    self.props.InsertVector2(h!("FitOffset"), vector(offset))?;
    self
      .props
      .InsertVector2(h!("RealOffset"), vector(real_offset))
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
    let [x, y, z] = room.pivot();
    self
      .props
      .InsertVector3(h!("Pivot"), Vector3 { X: x, Y: y, Z: z })?;
    self
      .props
      .InsertMatrix4x4(h!("View"), to_matrix4x4(&view_matrix(room)))
  }

  /// Puts the card's name where `position` has it.
  pub fn set_label_position(
    &self,
    position: OverviewLabelPosition,
  ) -> windows::core::Result<()> {
    let (edge, down) = match position {
      OverviewLabelPosition::Below => (1.0, 1.0),
      OverviewLabelPosition::Above => (-1.0, 0.0),
      OverviewLabelPosition::InsideTop => (-1.0, 1.0),
      OverviewLabelPosition::InsideBottom => (1.0, 0.0),
    };
    self.props.InsertScalar(h!("LabelEdge"), edge)?;
    self.props.InsertScalar(h!("LabelDown"), down)
  }

  /// Leans the card `about_x` and `about_y` degrees, springing there from
  /// where it leans now.
  pub fn lean_to(&self, about_x: f32, about_y: f32) -> crate::Result<()> {
    self.lean[0].aim(about_x)?;
    self.lean[1].aim(about_y)
  }

  /// Stands the card straight at once.
  pub fn unlean(&self) -> crate::Result<()> {
    self.lean.iter().try_for_each(|spring| spring.set(0.0))
  }
}

/// How a spring moves: its damping ratio and period.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SpringFeel {
  pub damping: f32,
  pub period: Duration,
}

/// A scalar property eased to wherever it is aimed by a spring, which
/// keeps its speed when aimed elsewhere mid-way.
pub(super) struct Spring {
  animation: SpringScalarNaturalMotionAnimation,
  props: CompositionPropertySet,
  name: HSTRING,

  /// Smallest change worth aiming anew for.
  step: f32,

  /// Where it was last aimed, as `f32` bits: shared with the composition
  /// thread, which makes it.
  aimed: AtomicU32,
}

impl Spring {
  /// Adds property `name`, at 0, to `props`, sprung by `feel`. Must run on
  /// the composition thread.
  pub fn bind(
    compositor: &Compositor,
    props: &CompositionPropertySet,
    name: &str,
    feel: SpringFeel,
    step: f32,
  ) -> windows::core::Result<Self> {
    let name = HSTRING::from(name);
    props.InsertScalar(&name, 0.0)?;
    let spring = compositor.CreateSpringScalarAnimation()?;
    spring.SetDampingRatio(feel.damping)?;
    spring.SetPeriod(feel.period.into())?;
    Ok(Self {
      animation: spring,
      props: props.clone(),
      name,
      step,
      aimed: AtomicU32::new(0.0_f32.to_bits()),
    })
  }

  /// Has it spring by `feel` from its next aim on.
  pub fn set_feel(&self, feel: SpringFeel) -> crate::Result<()> {
    self.animation.SetDampingRatio(feel.damping)?;
    self.animation.SetPeriod(feel.period.into())?;
    Ok(())
  }

  /// Springs it toward `value`, unless that is too near where it is
  /// aimed already.
  pub fn aim(&self, value: f32) -> crate::Result<()> {
    let aimed = f32::from_bits(self.aimed.load(Ordering::Relaxed));
    if (aimed - value).abs() < self.step {
      return Ok(());
    }
    self.aimed.store(value.to_bits(), Ordering::Relaxed);
    let target: IReference<f32> =
      PropertyValue::CreateSingle(value)?.cast()?;
    self.animation.SetFinalValue(&target)?;
    self.props.StartAnimation(&self.name, &self.animation)?;
    Ok(())
  }

  /// Puts it at `value` at once.
  pub fn set(&self, value: f32) -> crate::Result<()> {
    self.aimed.store(value.to_bits(), Ordering::Relaxed);
    self.props.StopAnimation(&self.name)?;
    self.props.InsertScalar(&self.name, value)?;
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
  cards: Vec<(CardHandles, Option<CardTarget>, CardTarget, Duration)>,
  fades: Vec<(Visual, Option<f32>, f32)>,
}

impl Motion {
  /// Moves a card to `target`, from `from` if given, starting `delay`
  /// after the rest; it holds its start until then.
  pub fn card(
    &mut self,
    handles: CardHandles,
    from: Option<CardTarget>,
    target: CardTarget,
    delay: Duration,
  ) {
    self.cards.push((handles, from, target, delay));
  }

  /// Fades `visual` to `opacity`, from `from` if given.
  pub fn fade(&mut self, visual: Visual, from: Option<f32>, opacity: f32) {
    self.fades.push((visual, from, opacity));
  }

  /// Puts everything where it goes at once.
  pub fn jump(self) -> crate::Result<()> {
    for (handles, _, target, _) in &self.cards {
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
      let ease = Ease::new(&compositor, &timing)?;

      // Without a start, a key frame animation starts from the value the
      // property has when it starts. A delayed one holds its start until
      // it moves, not the value it had before.
      let time = |animation: &KeyFrameAnimation,
                  delay: Duration|
       -> windows::core::Result<()> {
        animation.SetDuration(timing.duration.into())?;
        if !delay.is_zero() {
          animation.SetDelayTime(delay.into())?;
          animation.SetDelayBehavior(
            AnimationDelayBehavior::SetInitialValueBeforeDelay,
          )?;
        }
        Ok(())
      };
      let scalar = |target: &CompositionObject,
                    name: &HSTRING,
                    from: Option<f32>,
                    value: f32,
                    delay: Duration|
       -> windows::core::Result<()> {
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        ease.scalar(&animation, from, value)?;
        time(&animation.cast()?, delay)?;
        target.StartAnimation(name, &animation)
      };

      for (handles, from, target, delay) in &self.cards {
        let delay = *delay;
        let props: CompositionObject = handles.props.props.cast()?;
        let starts = from.as_ref().map(scalars);
        for (index, (name, value)) in
          scalars(target).into_iter().enumerate()
        {
          let start = starts.map(|starts| starts[index].1);
          scalar(&props, &HSTRING::from(name), start, value, delay)?;
        }

        let glide = compositor.CreateVector3KeyFrameAnimation()?;
        ease.vector3(
          &glide,
          from.as_ref().map(|from| center(&from.pose)),
          center(&target.pose),
        )?;
        time(&glide.cast()?, delay)?;
        props.StartAnimation(h!("Center"), &glide)?;

        let starts = from.as_ref().map(|from| opacities(handles, from));
        for (index, (visual, opacity)) in
          opacities(handles, target).into_iter().enumerate()
        {
          let start = starts.map(|starts| starts[index].1);
          scalar(&visual.cast()?, h!("Opacity"), start, opacity, delay)?;
        }
      }
      for (visual, from, opacity) in &self.fades {
        let visual = visual.cast()?;
        scalar(&visual, h!("Opacity"), *from, *opacity, Duration::ZERO)?;
      }
      Ok(())
    })
  }
}

/// A target's scalar properties, by name.
fn scalars(target: &CardTarget) -> [(&'static str, f32); 9] {
  [
    ("Scale", target.pose.scale),
    ("Roll", target.pose.roll),
    ("RotX", target.pose.rot_x),
    ("RotY", target.pose.rot_y),
    ("Orbit", target.pose.orbit),
    ("Bend", target.pose.bend),
    ("Radius", target.radius),
    ("LabelGap", target.label_gap),
    ("Real", target.pose.real),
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

/// Key frames from a start to an end along a motion's curve.
struct Ease {
  easing: CompositionEasingFunction,

  /// A spring's key frames, as `Timing::spring_keys`, drawn in straight
  /// lines; `None` for a Bézier curve, one key frame eased by `easing`.
  springs: Option<Vec<(f32, f32)>>,
}

impl Ease {
  fn new(
    compositor: &Compositor,
    timing: &Timing,
  ) -> windows::core::Result<Self> {
    // A key frame's default easing is a curve of its own, so a spring's
    // straight lines need a linear one.
    let easing = match timing.curve {
      Curve::Bezier(CubicBezier(x1, y1, x2, y2)) => compositor
        .CreateCubicBezierEasingFunction(
          Vector2 { X: x1, Y: y1 },
          Vector2 { X: x2, Y: y2 },
        )?
        .cast()?,
      Curve::Spring(_) => {
        compositor.CreateLinearEasingFunction()?.cast()?
      }
    };
    Ok(Self {
      easing,
      springs: timing.spring_keys(),
    })
  }

  /// Fills `animation` from `from`, or from where it is as it starts, to
  /// `to`.
  fn scalar(
    &self,
    animation: &ScalarKeyFrameAnimation,
    from: Option<f32>,
    to: f32,
  ) -> windows::core::Result<()> {
    if let Some(from) = from {
      animation.InsertKeyFrame(0.0, from)?;
    }
    let Some(keys) = &self.springs else {
      return animation.InsertKeyFrameWithEasingFunction(
        1.0,
        to,
        &self.easing,
      );
    };
    for &(t, k) in keys {
      match from {
        Some(from) => animation.InsertKeyFrameWithEasingFunction(
          t,
          from + (to - from) * k,
          &self.easing,
        )?,
        None => animation.InsertExpressionKeyFrameWithEasingFunction(
          t,
          &HSTRING::from(along("this.StartingValue", &to, k)),
          &self.easing,
        )?,
      }
    }
    Ok(())
  }

  /// As `scalar`, for a `Vector3`.
  fn vector3(
    &self,
    animation: &Vector3KeyFrameAnimation,
    from: Option<Vector3>,
    to: Vector3,
  ) -> windows::core::Result<()> {
    if let Some(from) = from {
      animation.InsertKeyFrame(0.0, from)?;
    }
    let Some(keys) = &self.springs else {
      return animation.InsertKeyFrameWithEasingFunction(
        1.0,
        to,
        &self.easing,
      );
    };
    let literal = format!("Vector3({}, {}, {})", to.X, to.Y, to.Z);
    for &(t, k) in keys {
      match from {
        Some(from) => animation.InsertKeyFrameWithEasingFunction(
          t,
          Vector3 {
            X: from.X + (to.X - from.X) * k,
            Y: from.Y + (to.Y - from.Y) * k,
            Z: from.Z + (to.Z - from.Z) * k,
          },
          &self.easing,
        )?,
        None => animation.InsertExpressionKeyFrameWithEasingFunction(
          t,
          &HSTRING::from(along("this.StartingValue", &literal, k)),
          &self.easing,
        )?,
      }
    }
    Ok(())
  }
}

/// An expression for the point `k` of the way from `from` to `to`, for
/// a key frame whose start is only known once it runs.
fn along(from: &str, to: &impl std::fmt::Display, k: f32) -> String {
  format!("{from} + ({to} - {from}) * {k}")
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
      timing: Timing::instant(),
    }
  }

  /// From `from` to `to` along `timing`, starting `delay` from now and
  /// holding `from` until then.
  pub fn new(
    from: Pose,
    to: Pose,
    timing: Timing,
    delay: Duration,
  ) -> Self {
    Self {
      from,
      to,
      start: Instant::now() + delay,
      timing,
    }
  }

  /// Where it ends.
  pub fn end(&self) -> Pose {
    self.to
  }

  /// The pose at `now`.
  pub fn pose(&self, now: Instant) -> Pose {
    let duration = self.timing.duration.as_secs_f32();
    if duration <= 0.0 {
      return self.to;
    }
    let gone = now.saturating_duration_since(self.start).as_secs_f32();
    let t = self.timing.at(gone / duration);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let (from, to) = (&self.from, &self.to);
    Pose {
      x: lerp(from.x, to.x),
      y: lerp(from.y, to.y),
      z: lerp(from.z, to.z),
      scale: lerp(from.scale, to.scale),
      roll: lerp(from.roll, to.roll),
      rot_x: lerp(from.rot_x, to.rot_x),
      rot_y: lerp(from.rot_y, to.rot_y),
      orbit: lerp(from.orbit, to.orbit),
      bend: lerp(from.bend, to.bend),
      opacity: lerp(from.opacity, to.opacity),
      real: lerp(from.real, to.real),
    }
  }
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::{CubicBezier, Curve, Timing, Track};
  use crate::{
    overview::layout::Pose, OverviewEasing, OverviewEasingPreset,
  };

  fn preset(preset: OverviewEasingPreset) -> CubicBezier {
    match Timing::new(0, OverviewEasing::Preset(preset)).curve {
      Curve::Bezier(bezier) => bezier,
      Curve::Spring(_) => unreachable!("a preset is a Bézier curve"),
    }
  }

  #[test]
  fn curves_run_from_start_to_end() {
    use OverviewEasingPreset::{Gentle, Linear, Smooth, Snappy};
    for curve in [Smooth, Snappy, Gentle, Linear].map(preset) {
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
  fn snappy_gets_most_of_the_way_early_and_smooth_starts_softer() {
    let (smooth, snappy) = (
      preset(OverviewEasingPreset::Smooth),
      preset(OverviewEasingPreset::Snappy),
    );
    assert!(snappy.at(0.3) > 0.7);
    assert!(smooth.at(0.05) < snappy.at(0.05));
  }

  #[test]
  fn a_track_goes_from_its_start_to_its_end() {
    let (from, to) =
      (Pose::real((100.0, 100.0)), Pose::flat((0.0, 0.0), 0.5));
    let track = Track::new(
      from,
      to,
      Timing::new(400, OverviewEasing::default()),
      Duration::ZERO,
    );
    let start = track.pose(track.start);
    assert!(
      (start.x - from.x).abs() < 1e-3 && (start.scale - 1.0).abs() < 1e-3
    );
    let end = track.pose(track.start + Duration::from_millis(400));
    assert!((end.x - to.x).abs() < 1e-3 && (end.scale - 0.5).abs() < 1e-3);
    assert_eq!(Track::at_rest(to).pose(Instant::now()), to);
  }

  #[test]
  fn a_delayed_track_holds_its_start_until_it_moves() {
    let (from, to) =
      (Pose::real((100.0, 100.0)), Pose::flat((0.0, 0.0), 0.5));
    let timing = Timing::new(400, OverviewEasing::default());
    let track = Track::new(from, to, timing, Duration::from_millis(200));
    assert_eq!(track.pose(Instant::now()), track.pose(track.start));
    assert!((track.pose(Instant::now()).x - from.x).abs() < 1e-3);
    let end = track.pose(track.start + Duration::from_millis(400));
    assert!((end.x - to.x).abs() < 1e-3);
  }

  #[test]
  fn a_spring_takes_its_own_time_and_ends_on_its_end() {
    let spring = OverviewEasing::Spring(crate::SpringParams::default());
    let timing = Timing::new(400, spring);
    assert_eq!(timing.duration, crate::SpringParams::default().duration());
    assert!(timing.at(0.0).abs() < 1e-3);
    assert!((timing.at(1.0) - 1.0).abs() < f32::EPSILON);
    assert!(Timing::new(0, spring).duration.is_zero());

    let keys = timing.spring_keys().unwrap_or_default();
    assert_eq!(keys.len(), usize::from(super::SPRING_KEYS));
    assert_eq!(keys.last(), Some(&(1.0, 1.0)));
    assert!(Timing::instant().spring_keys().is_none());
  }

  #[test]
  fn an_expression_key_frame_reads_its_start() {
    assert_eq!(
      super::along("this.StartingValue", &2.5, 0.5),
      "this.StartingValue + (2.5 - this.StartingValue) * 0.5"
    );
  }
}
