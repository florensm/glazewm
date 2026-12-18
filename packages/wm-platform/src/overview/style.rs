//! How the overview's cards are laid out, sized and moved, read from
//! `overview` in the config.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A card's place in the layout. Unset fields keep the place before it in
/// the chain from the front card.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize,
)]
#[serde(default)]
pub struct OverviewPose {
  /// Right of the screen's middle, as a part of the screen's width.
  pub x: Option<f32>,

  /// Below the middle of the cards' area, as a part of the screen's
  /// height.
  pub y: Option<f32>,

  /// Toward the viewer, as a part of the screen's width.
  pub z: Option<f32>,

  /// Times `card_size`.
  pub scale: Option<f32>,

  /// Degrees clockwise in the screen's plane.
  pub roll: Option<f32>,

  /// Degrees about the horizontal axis, the top going away.
  pub tilt: Option<f32>,

  /// Degrees about the upright axis, the right side coming forward.
  pub turn: Option<f32>,

  /// Degrees clockwise about `swing_center`, the card rolling with it.
  pub swing: Option<f32>,

  /// Degrees round a ring of `orbit_radius`, about an upright axis behind
  /// the screen's middle.
  pub orbit: Option<f32>,

  /// The arc the card's width is bent into, in degrees: positive brings
  /// its sides forward.
  pub bend: Option<f32>,

  /// From 0 (unseen) to 1.
  pub opacity: Option<f32>,
}

impl OverviewPose {
  /// Whether it bends a card.
  #[must_use]
  pub fn bends(&self) -> bool {
    self.bend.is_some_and(|bend| bend != 0.0)
  }
}

/// Where cards go in a state, as a change to where the layout puts them:
/// `x`, `y`, `z` and the turns add, `scale` and `opacity` multiply, and
/// `swing` isn't used.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCardStates {
  /// The selected card, by the keys or the cursor.
  pub selected: OverviewPose,

  /// The card under the cursor.
  pub hovered: OverviewPose,

  /// The card of the workspace its monitor displays.
  pub displayed: OverviewPose,

  /// Cards of workspaces without windows, the "+" card's included.
  pub empty: OverviewPose,

  /// Cards holding a window the search matches.
  pub hit: OverviewPose,

  /// Cards holding none, while searching.
  pub miss: OverviewPose,

  /// The cards of workspaces by name, e.g. to set one apart.
  pub workspaces: BTreeMap<String, OverviewPose>,
}

impl OverviewCardStates {
  /// Whether any state moves a card.
  #[must_use]
  pub fn moves(&self) -> bool {
    *self != Self::default()
  }

  /// Whether any state bends a card.
  #[must_use]
  pub fn bends(&self) -> bool {
    [
      &self.selected,
      &self.hovered,
      &self.displayed,
      &self.empty,
      &self.hit,
      &self.miss,
    ]
    .into_iter()
    .chain(self.workspaces.values())
    .any(OverviewPose::bends)
  }
}

/// How the cards are laid out: the front card's place, and each
/// neighbour's after and before it, the last `repeat` steps repeating for
/// cards past the list.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewLayout {
  /// Whether the selected card is the front one, the rest moving along
  /// as it changes; otherwise the first card is, and none move.
  pub follow_selection: bool,

  /// The largest a card is at scale 1, as parts of the screen's width
  /// and height, each from 0.05 to 1.
  pub card_size: [f32; 2],

  /// Cards further than this from the front one are hidden, at most 64.
  pub shown: u32,

  /// Cards per row, which the up and down keys move by; 0 for one row.
  /// 1 makes a column, moved through with up and down.
  pub columns: u32,

  /// How many of a side's last steps repeat past its list, from 1.
  pub repeat: u32,

  /// Where `swing` turns cards about: right of the screen's middle and
  /// below it, as parts of the screen's width and height.
  pub swing_center: [f32; 2],

  /// The radius of the ring `orbit` turns cards round, as a part of the
  /// screen's width, from 0.05 to 2.
  pub orbit_radius: f32,

  /// Whether cards turned away from the viewer fade out, rather than
  /// showing their backs.
  pub hide_backs: bool,

  /// Whether the shown cards are moved together so their middles span
  /// about the middle of the room, whatever their count.
  pub center: bool,

  /// How far each card strays from its place at most, field by field, by
  /// a pseudo-random amount from -1 to 1 times this, the same each time.
  pub wobble: OverviewPose,

  /// Picks the wobble's amounts; another seed strays differently.
  pub wobble_seed: u32,

  pub front: OverviewPose,

  /// The cards after the front one, nearest first, each from the one
  /// before.
  pub after: Vec<OverviewPose>,

  /// The cards before the front one, nearest first; `None` mirrors
  /// `after` about the screen's upright middle.
  pub before: Option<Vec<OverviewPose>>,
}

impl Default for OverviewLayout {
  /// What each key left out of a layout takes: a row, the side cards
  /// behind and turned toward the front one.
  fn default() -> Self {
    Self {
      follow_selection: true,
      card_size: [0.5, 0.55],
      shown: 6,
      columns: 0,
      repeat: 1,
      swing_center: [0.0, 2.0],
      orbit_radius: 0.42,
      hide_backs: true,
      center: false,
      wobble: OverviewPose::default(),
      wobble_seed: 0,
      front: OverviewPose::default(),
      after: vec![
        OverviewPose {
          x: Some(0.27),
          z: Some(-0.22),
          turn: Some(-50.0),
          ..OverviewPose::default()
        },
        OverviewPose {
          x: Some(0.35),
          ..OverviewPose::default()
        },
      ],
      before: None,
    }
  }
}

impl OverviewLayout {
  /// The overview's own layout: rows of three flat cards in reading
  /// order, as many rows as it takes, in the middle of the room.
  #[must_use]
  pub fn grid() -> Self {
    let x = |x: f32| OverviewPose {
      x: Some(x),
      ..OverviewPose::default()
    };
    Self {
      follow_selection: false,
      center: true,
      card_size: [0.25, 0.25],
      shown: 64,
      columns: 3,
      repeat: 3,
      after: vec![
        x(0.27),
        x(0.54),
        OverviewPose {
          x: Some(0.0),
          y: Some(0.29),
          ..OverviewPose::default()
        },
      ],
      ..Self::default()
    }
  }

  /// `card_size`, each within 0.05 and 1.
  #[must_use]
  pub fn clamped_card_size(&self) -> (f32, f32) {
    let fallback = Self::default().card_size;
    (
      clamped(self.card_size[0], (0.05, 1.0), fallback[0]),
      clamped(self.card_size[1], (0.05, 1.0), fallback[1]),
    )
  }

  #[must_use]
  pub fn clamped_shown(&self) -> usize {
    usize::try_from(self.shown.min(64)).unwrap_or(64)
  }

  /// `columns` among `count` cards, at most 64; all of them for 0.
  #[must_use]
  pub fn clamped_columns(&self, count: usize) -> usize {
    match usize::try_from(self.columns.min(64)).unwrap_or(0) {
      0 => count.max(1),
      columns => columns,
    }
  }

  /// `repeat`, at least 1; more than a side's steps repeats all of them.
  #[must_use]
  pub fn clamped_repeat(&self) -> usize {
    usize::try_from(self.repeat.clamp(1, 64)).unwrap_or(1)
  }

  /// `swing_center`, each within -10 and 10 screens.
  #[must_use]
  pub fn clamped_swing_center(&self) -> (f32, f32) {
    let fallback = Self::default().swing_center;
    (
      clamped(self.swing_center[0], (-10.0, 10.0), fallback[0]),
      clamped(self.swing_center[1], (-10.0, 10.0), fallback[1]),
    )
  }

  #[must_use]
  pub fn clamped_orbit_radius(&self) -> f32 {
    clamped(self.orbit_radius, (0.05, 2.0), Self::default().orbit_radius)
  }

  /// Whether any card is bent, and so drawn as strips.
  #[must_use]
  pub fn bends(&self) -> bool {
    std::iter::once(&self.front)
      .chain(std::iter::once(&self.wobble))
      .chain(&self.after)
      .chain(self.before.iter().flatten())
      .any(OverviewPose::bends)
  }
}

/// Where the search box sits.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewSearchPosition {
  /// In the margin above the cards.
  #[default]
  Top,

  /// In the middle of the screen, over the cards.
  Middle,

  /// In the margin below the cards.
  Bottom,
}

/// How the windows a search misses look.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewSearchMisses {
  /// Greyed and faded to `miss_opacity`.
  #[default]
  Dim,

  /// Gone from their cards, and not picked by a click.
  Hide,

  /// As they are.
  None,
}

/// What a search looks through.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverviewSearchField {
  /// Windows' titles.
  Title,

  /// Windows' process names.
  App,

  /// Workspaces' names, matched when no window is.
  Workspace,
}

/// How the overview's search looks and matches.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewSearch {
  pub position: OverviewSearchPosition,

  /// Height of the box's text, in logical pixels, from 8 to 48; `None`
  /// for the cards' `label_size`.
  pub text_size: Option<f32>,

  /// Rounding of the box, in logical pixels; `None` for round ends.
  pub corner_radius: Option<f32>,

  pub misses: OverviewSearchMisses,

  /// How opaque a dimmed miss stays, from 0 to 1.
  pub miss_opacity: f32,

  /// What it looks through.
  #[serde(rename = "match")]
  pub fields: Vec<OverviewSearchField>,

  /// Whether a word also matches its letters in order with others
  /// between, e.g. `vsc` in "Visual Studio Code".
  pub fuzzy: bool,

  /// How dark a card with no matching window turns, from 0 (not at all)
  /// to 0.9.
  pub empty_card_dim: f32,

  /// Whether the cards with hits gather, laid out as if alone, and the
  /// rest go.
  pub gather: bool,
}

impl Default for OverviewSearch {
  fn default() -> Self {
    Self {
      position: OverviewSearchPosition::default(),
      text_size: None,
      corner_radius: None,
      misses: OverviewSearchMisses::default(),
      miss_opacity: 0.35,
      fields: vec![
        OverviewSearchField::Title,
        OverviewSearchField::App,
        OverviewSearchField::Workspace,
      ],
      fuzzy: false,
      empty_card_dim: 0.0,
      gather: false,
    }
  }
}

impl OverviewSearch {
  /// `text_size` within 8 and 48, or `None` to take the labels'.
  #[must_use]
  pub fn clamped_text_size(&self) -> Option<f32> {
    self
      .text_size
      .filter(|size| size.is_finite())
      .map(|size| size.clamp(8.0, 48.0))
  }

  /// `corner_radius`, at least 0, or `None` for round ends.
  #[must_use]
  pub fn clamped_corner_radius(&self) -> Option<f32> {
    self
      .corner_radius
      .filter(|radius| radius.is_finite())
      .map(|radius| radius.max(0.0))
  }

  /// How much of a miss's opacity goes, and how grey it turns, from 0
  /// to 1.
  #[must_use]
  pub fn miss_look(&self) -> (f32, f32) {
    match self.misses {
      OverviewSearchMisses::Dim => (
        1.0
          - clamped(
            self.miss_opacity,
            (0.0, 1.0),
            Self::default().miss_opacity,
          ),
        0.55,
      ),
      OverviewSearchMisses::Hide => (1.0, 0.0),
      OverviewSearchMisses::None => (0.0, 0.0),
    }
  }

  #[must_use]
  pub fn looks_in(&self, field: OverviewSearchField) -> bool {
    self.fields.contains(&field)
  }

  #[must_use]
  pub fn clamped_empty_card_dim(&self) -> f32 {
    clamped(self.empty_card_dim, (0.0, 0.9), 0.0)
  }
}

/// How the overview comes in over the desktop and goes again.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewTransition {
  /// The desktop shrinks into its card, and the card grows back into it.
  #[default]
  Zoom,

  /// The cards fade in where they rest, growing a little.
  Fade,

  /// The cards rise from below as they fade in, and sink as they go.
  Rise,

  /// At once.
  None,
}

/// The order cards start their opening or closing in, one after another.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewStaggerOrder {
  /// Nearest the selected card first, spreading out.
  #[default]
  FromSelected,

  /// Furthest from the selected card first, closing in.
  ToSelected,

  LeftToRight,
  RightToLeft,
  TopToBottom,
  BottomToTop,

  /// Shuffled, the same each time.
  Random,
}

/// How cards come in as the overview opens: from where, and one after
/// another in which order.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCardsOpen {
  /// Where cards start, as a change from where they rest, in place of
  /// `transition`'s start; unset (default) keeps that.
  pub from: OverviewPose,

  /// Between one card's start and the next's, from 0 to 200.
  pub stagger_ms: u32,

  pub order: OverviewStaggerOrder,
}

/// How cards go as the overview closes: to where, and one after another
/// in which order.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCardsClose {
  /// Where cards end, as a change from where they rest, in place of
  /// `transition`'s end; unset (default) keeps that.
  pub to: OverviewPose,

  /// Between one card's start and the next's, from 0 to 200.
  pub stagger_ms: u32,

  pub order: OverviewStaggerOrder,
}

impl Default for OverviewCardsClose {
  fn default() -> Self {
    Self {
      to: OverviewPose::default(),
      stagger_ms: 0,
      order: OverviewStaggerOrder::ToSelected,
    }
  }
}

/// The longest cards' starts spread over, so many cards still come in
/// quickly.
const STAGGER_SPREAD_MS: u32 = 1000;

/// A step of `stagger_ms`, at most 200, shortened so `steps` of them
/// spread over at most `STAGGER_SPREAD_MS`.
fn stagger_step_ms(stagger_ms: u32, steps: usize) -> u32 {
  let steps = u32::try_from(steps.max(1)).unwrap_or(u32::MAX);
  stagger_ms.min(200).min(STAGGER_SPREAD_MS / steps)
}

impl OverviewCardsOpen {
  /// Between starts, for `steps` steps of them.
  #[must_use]
  pub fn step_ms(&self, steps: usize) -> u32 {
    stagger_step_ms(self.stagger_ms, steps)
  }
}

impl OverviewCardsClose {
  /// Between starts, for `steps` steps of them.
  #[must_use]
  pub fn step_ms(&self, steps: usize) -> u32 {
    stagger_step_ms(self.stagger_ms, steps)
  }
}

/// An easing curve's shape, by name.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewEasingPreset {
  /// A soft start and a long, gentle settle.
  #[default]
  Smooth,

  /// Most of the way at once, then settling.
  Snappy,

  /// Slow at both ends.
  Gentle,

  /// Even speed throughout.
  Linear,
}

/// The curve motions ease along: a preset, or a CSS-style cubic Bézier's
/// control points `[x1, y1, x2, y2]`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OverviewEasing {
  Preset(OverviewEasingPreset),
  Custom([f32; 4]),
}

impl Default for OverviewEasing {
  fn default() -> Self {
    Self::Preset(OverviewEasingPreset::default())
  }
}

impl OverviewEasing {
  /// Its control points; a custom curve's `x`s kept within 0 and 1, as
  /// composition needs them, and the default for points not numbers.
  #[must_use]
  pub fn points(self) -> [f32; 4] {
    match self {
      Self::Preset(OverviewEasingPreset::Smooth) => [0.25, 0.1, 0.0, 1.0],
      Self::Preset(OverviewEasingPreset::Snappy) => [0.16, 1.0, 0.3, 1.0],
      Self::Preset(OverviewEasingPreset::Gentle) => [0.45, 0.0, 0.25, 1.0],
      Self::Preset(OverviewEasingPreset::Linear) => [0.0, 0.0, 1.0, 1.0],
      Self::Custom(points) if points.iter().all(|p| p.is_finite()) => [
        points[0].clamp(0.0, 1.0),
        points[1].clamp(-2.0, 3.0),
        points[2].clamp(0.0, 1.0),
        points[3].clamp(-2.0, 3.0),
      ],
      Self::Custom(_) => Self::default().points(),
    }
  }
}

/// A layout used in place of `OverviewCards::layout` on the monitors and
/// at the workspace counts it names.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewLayoutRule {
  /// The monitor, numbered from 0 left to right; `None` for any.
  pub monitor: Option<u32>,

  /// Fewest workspaces on the monitor it applies with; `None` for any.
  pub min_workspaces: Option<u32>,

  /// Most workspaces on the monitor it applies with; `None` for any.
  pub max_workspaces: Option<u32>,

  pub layout: OverviewLayout,
}

impl OverviewLayoutRule {
  /// Whether it applies to monitor `monitor` with `workspaces` workspaces.
  #[must_use]
  pub fn applies(&self, monitor: usize, workspaces: usize) -> bool {
    let fits = |bound: Option<u32>, check: fn(usize, usize) -> bool| {
      bound.is_none_or(|bound| {
        usize::try_from(bound).is_ok_and(|bound| check(workspaces, bound))
      })
    };
    self
      .monitor
      .is_none_or(|wanted| usize::try_from(wanted) == Ok(monitor))
      && fits(self.min_workspaces, |count, min| count >= min)
      && fits(self.max_workspaces, |count, max| count <= max)
  }
}

/// How the overview's cards are laid out, sized and moved. Lengths are
/// logical pixels.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCards {
  /// Where each card goes.
  pub layout: OverviewLayout,

  /// Layouts for some monitors or workspace counts; the first that
  /// applies takes `layout`'s place.
  pub layout_rules: Vec<OverviewLayoutRule>,

  /// Where cards go as they are selected, or found or missed by a search.
  pub states: OverviewCardStates,

  /// How cards come in as it opens.
  pub open: OverviewCardsOpen,

  /// How cards go as it closes.
  pub close: OverviewCardsClose,

  /// Times the layout's `card_size`, from 0.5 to 2.
  pub card_scale: f32,

  /// Space kept free along the screen's edges, from 0 to 300.
  pub margin: f32,

  /// How dark the wallpaper behind the cards turns, from 0 to 1.
  pub dim: f32,

  /// Length of the opening and of moves within the overview, in
  /// milliseconds, from 0 (instant) to 1500.
  pub duration_ms: u32,

  /// Length of the closing, as `duration_ms`; `None` for the same.
  pub close_duration_ms: Option<u32>,

  /// How it comes in and goes.
  pub transition: OverviewTransition,

  /// The curve its motions ease along.
  pub easing: OverviewEasing,

  /// Height of a workspace's name under its card, from 8 to 40.
  pub label_size: f32,

  /// How far the card under the cursor leans toward it, in degrees, from
  /// 0 (not at all) to 15.
  pub lean: f32,

  /// How dark the other cards turn while one is selected, from 0 (not at
  /// all) to 0.8.
  pub selection_dim: f32,

  /// Whether each card has its workspace's name under it.
  pub show_labels: bool,
}

impl Default for OverviewCards {
  fn default() -> Self {
    Self {
      layout: OverviewLayout::grid(),
      layout_rules: Vec::new(),
      states: OverviewCardStates::default(),
      open: OverviewCardsOpen::default(),
      close: OverviewCardsClose::default(),
      card_scale: 1.0,
      margin: 64.0,
      dim: 0.45,
      duration_ms: 380,
      close_duration_ms: None,
      transition: OverviewTransition::default(),
      easing: OverviewEasing::default(),
      label_size: 15.0,
      lean: 6.0,
      selection_dim: 0.28,
      show_labels: true,
    }
  }
}

impl OverviewCards {
  /// These cards as monitor `monitor` with `workspaces` workspaces shows
  /// them: with the layout of the first rule that applies.
  #[must_use]
  pub fn for_screen(&self, monitor: usize, workspaces: usize) -> Self {
    let mut cards = self.clone();
    if let Some(rule) = self
      .layout_rules
      .iter()
      .find(|rule| rule.applies(monitor, workspaces))
    {
      cards.layout = rule.layout.clone();
    }
    cards
  }

  /// Whether cards are bent, and so drawn as strips.
  #[must_use]
  pub fn bends(&self) -> bool {
    self.states.bends() || self.layout.bends()
  }

  #[must_use]
  pub fn clamped_card_scale(&self) -> f32 {
    clamped(self.card_scale, (0.5, 2.0), Self::default().card_scale)
  }

  #[must_use]
  pub fn clamped_margin(&self) -> f32 {
    clamped(self.margin, (0.0, 300.0), Self::default().margin)
  }

  #[must_use]
  pub fn clamped_dim(&self) -> f32 {
    clamped(self.dim, (0.0, 1.0), Self::default().dim)
  }

  /// Length of moves within the overview.
  #[must_use]
  pub fn clamped_duration_ms(&self) -> u32 {
    self.duration_ms.min(1500)
  }

  /// Length of the opening, or of the closing if `is_closing`.
  #[must_use]
  pub fn transition_ms(&self, is_closing: bool) -> u32 {
    if self.transition == OverviewTransition::None {
      return 0;
    }
    if is_closing {
      self.close_duration_ms.unwrap_or(self.duration_ms).min(1500)
    } else {
      self.clamped_duration_ms()
    }
  }

  #[must_use]
  pub fn clamped_selection_dim(&self) -> f32 {
    clamped(
      self.selection_dim,
      (0.0, 0.8),
      Self::default().selection_dim,
    )
  }

  #[must_use]
  pub fn clamped_label_size(&self) -> f32 {
    clamped(self.label_size, (8.0, 40.0), Self::default().label_size)
  }

  #[must_use]
  pub fn clamped_lean(&self) -> f32 {
    clamped(self.lean, (0.0, 15.0), Self::default().lean)
  }
}

/// `value` within `min` and `max`, or `fallback` if it isn't a number.
fn clamped(value: f32, (min, max): (f32, f32), fallback: f32) -> f32 {
  if value.is_finite() {
    value.clamp(min, max)
  } else {
    fallback
  }
}

#[cfg(test)]
mod tests {
  use super::{
    OverviewCards, OverviewCardsClose, OverviewCardsOpen, OverviewEasing,
    OverviewLayout, OverviewLayoutRule, OverviewTransition,
  };

  #[test]
  fn settings_are_kept_within_their_ranges() {
    let style = OverviewCards {
      margin: -3.0,
      dim: f32::NAN,
      duration_ms: 9000,
      ..OverviewCards::default()
    };
    assert!(style.clamped_margin().abs() < f32::EPSILON);
    assert!(
      (style.clamped_dim() - OverviewCards::default().dim).abs()
        < f32::EPSILON
    );
    assert_eq!(style.clamped_duration_ms(), 1500);
  }

  #[test]
  fn the_first_layout_rule_that_applies_takes_the_layouts_place() {
    let layout = |columns| OverviewLayout {
      columns,
      ..OverviewLayout::default()
    };
    let cards = OverviewCards {
      layout: layout(3),
      layout_rules: vec![
        OverviewLayoutRule {
          monitor: Some(1),
          layout: layout(1),
          ..OverviewLayoutRule::default()
        },
        OverviewLayoutRule {
          min_workspaces: Some(2),
          max_workspaces: Some(4),
          layout: layout(4),
          ..OverviewLayoutRule::default()
        },
      ],
      ..OverviewCards::default()
    };
    let columns = |monitor, workspaces| {
      cards.for_screen(monitor, workspaces).layout.columns
    };
    assert_eq!(columns(1, 3), 1);
    assert_eq!(columns(0, 3), 4);
    assert_eq!(columns(0, 2), 4);
    assert_eq!(columns(0, 4), 4);
    assert_eq!(columns(0, 1), 3);
    assert_eq!(columns(2, 5), 3);
  }

  #[test]
  fn a_bending_state_makes_cards_bendable_in_any_layout() {
    let mut style = OverviewCards::default();
    assert!(!style.bends());
    assert!(!style.states.moves());

    style.states.hit.bend = Some(-30.0);
    assert!(style.bends());
    assert!(style.states.moves());
  }

  #[test]
  fn staggers_spread_over_a_second_at_most() {
    let open = OverviewCardsOpen {
      stagger_ms: 60,
      ..OverviewCardsOpen::default()
    };
    assert_eq!(open.step_ms(5), 60);
    assert_eq!(open.step_ms(40), 25);
    assert_eq!(open.step_ms(0), 60);
    let close = OverviewCardsClose {
      stagger_ms: 900,
      ..OverviewCardsClose::default()
    };
    assert_eq!(close.step_ms(2), 200);
  }

  #[test]
  fn closing_takes_its_own_length_or_the_opening_one() {
    let style = OverviewCards {
      duration_ms: 300,
      close_duration_ms: Some(200),
      ..OverviewCards::default()
    };
    assert_eq!(style.transition_ms(false), 300);
    assert_eq!(style.transition_ms(true), 200);
    let same = OverviewCards {
      close_duration_ms: None,
      ..style.clone()
    };
    assert_eq!(same.transition_ms(true), 300);
    let none = OverviewCards {
      transition: OverviewTransition::None,
      ..style
    };
    assert_eq!(none.transition_ms(false), 0);
    // Moves within the overview keep theirs.
    assert_eq!(none.clamped_duration_ms(), 300);
  }

  #[test]
  fn custom_easings_keep_their_xs_within_bounds() {
    assert_eq!(
      OverviewEasing::Custom([0.2, 1.4, 1.5, 1.0]).points(),
      [0.2, 1.4, 1.0, 1.0]
    );
    assert_eq!(
      OverviewEasing::Custom([f32::NAN, 0.0, 0.0, 1.0]).points(),
      OverviewEasing::default().points()
    );
  }
}
