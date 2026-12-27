//! How the overview's cards are laid out, sized and moved, read from
//! `overview` in the config.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Color, MonitorSelector, OverviewScreen, SpringParams};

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

  /// Thickness of the line round each window it finds, in logical pixels,
  /// from 0 (none) to 12.
  pub hit_outline: f32,

  /// Color of that line; `None` for the accent color.
  pub hit_color: Option<Color>,

  /// Color of the search box's text while it finds nothing.
  pub no_match_color: Color,

  /// Whether the box shakes as what is typed finds nothing.
  pub shake: bool,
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
      hit_outline: 2.0,
      hit_color: None,
      no_match_color: Color {
        r: 0xf3,
        g: 0x8b,
        b: 0xa8,
        a: 0xff,
      },
      shake: true,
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
  pub fn clamped_hit_outline(&self) -> f32 {
    clamped(self.hit_outline, (0.0, 12.0), 2.0)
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

  /// Length of the opening, from 0 to 1500; `None` for `duration_ms`.
  pub duration_ms: Option<u32>,

  /// The curve the opening eases along; `None` for `easing`.
  pub easing: Option<OverviewEasing>,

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

  /// Length of the closing, from 0 to 1500; `None` for `duration_ms`.
  pub duration_ms: Option<u32>,

  /// The curve the closing eases along; `None` for `easing`.
  pub easing: Option<OverviewEasing>,

  /// Between one card's start and the next's, from 0 to 200.
  pub stagger_ms: u32,

  pub order: OverviewStaggerOrder,
}

impl Default for OverviewCardsClose {
  fn default() -> Self {
    Self {
      to: OverviewPose::default(),
      duration_ms: None,
      easing: None,
      stagger_ms: 0,
      order: OverviewStaggerOrder::ToSelected,
    }
  }
}

/// How cards move within the open overview: as the selection, a state or
/// a search moves them.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize,
)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCardsMoves {
  /// Length of a move, from 0 to 1500; `None` for `duration_ms`.
  pub duration_ms: Option<u32>,

  /// The curve moves ease along; `None` for `easing`.
  pub easing: Option<OverviewEasing>,
}

/// How windows look on a card, besides as on the desktop. Each change
/// fades out as a card grows into the desktop, so the zoom still ends on
/// the desktop as it is. Lengths are logical pixels on the card.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewCardWindows {
  /// Space each window gives up all round, shrinking about its middle,
  /// from 0 to 24: twice this between windows that touch.
  pub gap: f32,

  /// Radius of their corners, from 0 to 48; `None` as Windows rounds
  /// them.
  pub corner_radius: Option<f32>,

  /// Whether each window shows its app's icon.
  pub icons: bool,

  /// Whether each window shows its title.
  pub titles: bool,

  /// Height of the icon and title's badge, from 16 to 64.
  pub badge_size: f32,

  /// Where on its window the badge goes.
  pub badge_position: OverviewBadgePosition,

  /// Whether each window shows live, as a capture; otherwise as a tile of
  /// the surface color, which its badge shows the app of, and nothing is
  /// captured.
  pub previews: bool,

  /// When minimized windows show on their cards.
  pub minimized: OverviewMinimizedWindows,

  /// Spreading windows out side by side.
  pub expose: OverviewExpose,
}

/// An exposé: a card's windows moved apart so each shows whole, in place
/// of where they sit on the desktop.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewExpose {
  /// How the windows are arranged; `off` leaves them where they are.
  pub style: OverviewExposeStyle,

  /// The cards that spread their windows.
  pub cards: OverviewExposeCards,

  /// Space between windows, in logical pixels on the card, from 0 to 120.
  pub gap: f32,

  /// The part of the card the windows take at most, from 0.3 to 1.
  pub max_size: f32,

  /// How much a `cluster` grows small windows against large ones, from 0
  /// to 0.6; never past their own size.
  pub small_window_boost: f32,

  /// Whether a stack's hidden tabs show too, each as a window.
  pub stack_tabs: bool,

  /// How much the selected window grows, from 0 to 0.3.
  pub lift: f32,

  /// What the arrow keys go through.
  pub arrow_keys: OverviewExposeKeys,

  /// How windows move to their places as those change.
  pub motion: OverviewExposeMotion,

  /// What a search does to the windows it finds.
  pub search: OverviewExposeSearch,

  /// The size a search's misses shrink to as they fade, from 0 to 1.
  pub miss_scale: f32,
}

impl Default for OverviewExpose {
  fn default() -> Self {
    Self {
      style: OverviewExposeStyle::default(),
      cards: OverviewExposeCards::default(),
      gap: 32.0,
      max_size: 0.92,
      small_window_boost: 0.0,
      stack_tabs: true,
      lift: 0.03,
      arrow_keys: OverviewExposeKeys::default(),
      motion: OverviewExposeMotion::default(),
      search: OverviewExposeSearch::default(),
      miss_scale: 0.8,
    }
  }
}

impl OverviewExpose {
  #[must_use]
  pub fn is_on(&self) -> bool {
    self.style != OverviewExposeStyle::Off
  }

  /// Whether a stack's hidden tabs show, and a search finds them.
  #[must_use]
  pub fn shows_tabs(&self) -> bool {
    self.is_on() && self.stack_tabs
  }

  #[must_use]
  pub fn clamped_gap(&self) -> f32 {
    clamped(self.gap, (0.0, 120.0), 32.0)
  }

  #[must_use]
  pub fn clamped_max_size(&self) -> f32 {
    clamped(self.max_size, (0.3, 1.0), 0.92)
  }

  #[must_use]
  pub fn clamped_small_window_boost(&self) -> f32 {
    clamped(self.small_window_boost, (0.0, 0.6), 0.0)
  }

  #[must_use]
  pub fn clamped_lift(&self) -> f32 {
    clamped(self.lift, (0.0, 0.3), 0.03)
  }

  #[must_use]
  pub fn clamped_miss_scale(&self) -> f32 {
    clamped(self.miss_scale, (0.0, 1.0), 0.8)
  }
}

/// How an exposé arranges windows.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeStyle {
  /// Not at all: they stay where they sit on the desktop.
  #[default]
  Off,

  /// Shrunk together, each about where it sits on the desktop, pushed
  /// apart only as far as needed.
  Cluster,

  /// In even cells, in reading order.
  Grid,

  /// In rows, all as tall as each other.
  Rows,
}

/// The cards that spread their windows.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeCards {
  #[default]
  All,

  /// Each screen's selected card, spreading as it is selected.
  Selected,
}

/// What the arrow keys go through while windows are spread.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeKeys {
  /// The windows, and past a card's last one, the card beside it.
  #[default]
  Windows,

  /// Only the cards.
  Cards,
}

/// How spread windows move to their places as those change.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeMotion {
  /// Gliding, without overshoot.
  #[default]
  Smooth,

  /// As `smooth`, in about half the time.
  Snappy,

  /// Overshooting a little, then settling.
  Bouncy,

  /// At once.
  None,
}

/// What a search does to a spread card's windows.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewExposeSearch {
  /// Those it finds spread over the card anew, the rest going.
  #[default]
  Gather,

  /// They stay where they are, misses looking as `search.misses` has it.
  Stay,
}

/// When minimized windows show on their cards: as tiles of the surface
/// color with their app's icon and title, where they are restored to.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewMinimizedWindows {
  /// Only while a search finds them.
  #[default]
  Search,

  /// Always, over the other windows.
  Always,

  /// Never, and a search doesn't find them.
  Hidden,
}

impl Default for OverviewCardWindows {
  fn default() -> Self {
    Self {
      gap: 0.0,
      corner_radius: None,
      icons: false,
      titles: false,
      badge_size: 28.0,
      badge_position: OverviewBadgePosition::default(),
      previews: true,
      minimized: OverviewMinimizedWindows::default(),
      expose: OverviewExpose::default(),
    }
  }
}

impl OverviewCardWindows {
  #[must_use]
  pub fn clamped_gap(&self) -> f32 {
    clamped(self.gap, (0.0, 24.0), 0.0)
  }

  #[must_use]
  pub fn clamped_corner_radius(&self) -> Option<f32> {
    self
      .corner_radius
      .filter(|radius| radius.is_finite())
      .map(|radius| radius.clamp(0.0, 48.0))
  }

  #[must_use]
  pub fn clamped_badge_size(&self) -> f32 {
    clamped(self.badge_size, (16.0, 64.0), 28.0)
  }

  /// Whether windows show a badge at all.
  #[must_use]
  pub fn has_badge(&self) -> bool {
    self.icons || self.titles
  }
}

/// Where on its window a window's badge goes, centered across it.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewBadgePosition {
  Top,
  Middle,
  #[default]
  Bottom,
}

impl OverviewBadgePosition {
  /// The edge it goes by, from the window's middle: -1 the top, 1 the
  /// bottom, 0 for neither.
  pub(super) fn side(self) -> f32 {
    match self {
      Self::Top => -1.0,
      Self::Middle => 0.0,
      Self::Bottom => 1.0,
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

/// The curve motions ease along: a preset, a spring as the WM's
/// animations take it (`"spring(0.7, 400)"`), or a CSS-style cubic
/// Bézier's control points `[x1, y1, x2, y2]`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OverviewEasing {
  Preset(OverviewEasingPreset),

  /// Runs as long as the spring takes to settle, whatever the length the
  /// motion is given.
  #[serde(with = "spring_text")]
  Spring(SpringParams),

  Custom([f32; 4]),
}

/// A spring as the text `SpringParams` reads and writes.
mod spring_text {
  use serde::{Deserialize, Deserializer, Serializer};

  use crate::SpringParams;

  pub fn serialize<S: Serializer>(
    spring: &SpringParams,
    serializer: S,
  ) -> Result<S::Ok, S::Error> {
    serializer.collect_str(spring)
  }

  pub fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
  ) -> Result<SpringParams, D::Error> {
    String::deserialize(deserializer)?
      .parse()
      .map_err(serde::de::Error::custom)
  }
}

/// The shape of an easing: a cubic Bézier's control points, or a spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverviewCurve {
  Bezier([f32; 4]),
  Spring(SpringParams),
}

impl Default for OverviewEasing {
  fn default() -> Self {
    Self::Preset(OverviewEasingPreset::default())
  }
}

impl OverviewEasing {
  /// Its shape: a custom curve's `x`s kept within 0 and 1, as
  /// composition needs them, and the default for points not numbers.
  #[must_use]
  pub fn curve(self) -> OverviewCurve {
    match self {
      Self::Spring(spring) => OverviewCurve::Spring(spring),
      bezier => OverviewCurve::Bezier(bezier.points()),
    }
  }

  /// Its control points as a cubic Bézier; the default's for a spring.
  fn points(self) -> [f32; 4] {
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
      Self::Custom(_) | Self::Spring(_) => Self::default().points(),
    }
  }
}

/// A layout used in place of `OverviewCards::layout` on the monitors and
/// at the workspace counts it names.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct OverviewLayoutRule {
  /// The monitor; `None` for any.
  pub monitor: Option<MonitorSelector>,

  /// Fewest workspaces on the monitor it applies with; `None` for any.
  pub min_workspaces: Option<u32>,

  /// Most workspaces on the monitor it applies with; `None` for any.
  pub max_workspaces: Option<u32>,

  pub layout: OverviewLayout,
}

impl OverviewLayoutRule {
  /// Whether it applies to `screen`'s monitor with `workspaces`
  /// workspaces.
  #[must_use]
  pub fn applies(
    &self,
    screen: &OverviewScreen,
    workspaces: usize,
  ) -> bool {
    let fits = |bound: Option<u32>, check: fn(usize, usize) -> bool| {
      bound.is_none_or(|bound| {
        usize::try_from(bound).is_ok_and(|bound| check(workspaces, bound))
      })
    };
    self.monitor.as_ref().is_none_or(|monitor| {
      monitor
        .matches(screen.number, screen.names.iter().map(String::as_str))
    }) && fits(self.min_workspaces, |count, min| count >= min)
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

  /// Length of every motion that sets none of its own, in milliseconds,
  /// from 0 (instant) to 1500.
  pub duration_ms: u32,

  /// How cards move within the open overview.
  pub moves: OverviewCardsMoves,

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

  /// Where a card's name goes.
  pub label_position: OverviewLabelPosition,

  /// How windows look on a card.
  pub windows: OverviewCardWindows,
}

/// Where a card's name goes, centered across it.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewLabelPosition {
  /// Under the card, in room the layout keeps for it.
  #[default]
  Below,

  /// Over the card, in room the layout keeps for it.
  Above,

  /// On the card, along its top edge.
  InsideTop,

  /// On the card, along its bottom edge.
  InsideBottom,
}

impl OverviewLabelPosition {
  /// Whether the name goes on the card, taking no room of the layout's.
  #[must_use]
  pub fn is_inside(self) -> bool {
    matches!(self, Self::InsideTop | Self::InsideBottom)
  }

  /// Whether the name goes along the card's top edge.
  #[must_use]
  pub fn is_at_top(self) -> bool {
    matches!(self, Self::Above | Self::InsideTop)
  }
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
      moves: OverviewCardsMoves::default(),
      transition: OverviewTransition::default(),
      easing: OverviewEasing::default(),
      label_size: 15.0,
      lean: 6.0,
      selection_dim: 0.28,
      show_labels: true,
      label_position: OverviewLabelPosition::default(),
      windows: OverviewCardWindows::default(),
    }
  }
}

impl OverviewCards {
  /// These cards as `screen`'s monitor with `workspaces` workspaces shows
  /// them: with the layout of the first rule that applies.
  #[must_use]
  pub fn for_screen(
    &self,
    screen: &OverviewScreen,
    workspaces: usize,
  ) -> Self {
    let mut cards = self.clone();
    if let Some(rule) = self
      .layout_rules
      .iter()
      .find(|rule| rule.applies(screen, workspaces))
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
  /// Length and curve of the opening, or of the closing if
  /// `is_closing`: none for no `transition`.
  #[must_use]
  pub fn transition_timing(
    &self,
    is_closing: bool,
  ) -> (u32, OverviewEasing) {
    let (duration_ms, easing) = if is_closing {
      (self.close.duration_ms, self.close.easing)
    } else {
      (self.open.duration_ms, self.open.easing)
    };
    let timing = self.timing(duration_ms, easing);
    if self.transition == OverviewTransition::None {
      (0, timing.1)
    } else {
      timing
    }
  }

  /// Length and curve of a move within the open overview.
  #[must_use]
  pub fn move_timing(&self) -> (u32, OverviewEasing) {
    self.timing(self.moves.duration_ms, self.moves.easing)
  }

  /// `duration_ms` and `easing`, or these cards' own for `None`s, the
  /// length at most 1500.
  fn timing(
    &self,
    duration_ms: Option<u32>,
    easing: Option<OverviewEasing>,
  ) -> (u32, OverviewEasing) {
    (
      duration_ms.unwrap_or(self.duration_ms).min(1500),
      easing.unwrap_or(self.easing),
    )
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
    OverviewBadgePosition, OverviewCardWindows, OverviewCards,
    OverviewCardsClose, OverviewCardsMoves, OverviewCardsOpen,
    OverviewCurve, OverviewEasing, OverviewEasingPreset, OverviewLayout,
    OverviewLayoutRule, OverviewTransition,
  };
  use crate::{MonitorSelector, OverviewScreen, SpringParams};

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
    assert_eq!(style.move_timing().0, 1500);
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
          monitor: Some(MonitorSelector::Number(1)),
          layout: layout(1),
          ..OverviewLayoutRule::default()
        },
        OverviewLayoutRule {
          monitor: Some(MonitorSelector::Name("DEL40A3".to_string())),
          layout: layout(2),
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
    let named = |number, names: &[&str], workspaces| {
      let screen = OverviewScreen {
        number,
        names: names.iter().map(ToString::to_string).collect(),
        ..OverviewScreen::default()
      };
      cards.for_screen(&screen, workspaces).layout.columns
    };
    let columns = |number, workspaces| named(number, &[], workspaces);
    assert_eq!(named(3, &["DEL40A3", r"\\.\DISPLAY1"], 3), 2);
    assert_eq!(named(3, &["GSM5B55"], 3), 4);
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
  fn each_stage_takes_its_own_timing_or_the_cards_own() {
    let snappy = OverviewEasing::Preset(OverviewEasingPreset::Snappy);
    let style = OverviewCards {
      duration_ms: 300,
      easing: OverviewEasing::Preset(OverviewEasingPreset::Gentle),
      close: OverviewCardsClose {
        duration_ms: Some(200),
        easing: Some(snappy),
        ..OverviewCardsClose::default()
      },
      moves: OverviewCardsMoves {
        duration_ms: Some(9000),
        easing: None,
      },
      ..OverviewCards::default()
    };
    assert_eq!(style.transition_timing(false), (300, style.easing));
    assert_eq!(style.transition_timing(true), (200, snappy));
    assert_eq!(style.move_timing(), (1500, style.easing));
    let none = OverviewCards {
      transition: OverviewTransition::None,
      ..style
    };
    assert_eq!(none.transition_timing(false).0, 0);
    assert_eq!(none.transition_timing(true).0, 0);
    // Moves within the overview keep theirs.
    assert_eq!(none.move_timing().0, 1500);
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

  #[test]
  fn springs_read_and_write_as_text() {
    let read = |text: &str| serde_yaml::from_str::<OverviewEasing>(text);
    assert_eq!(
      read("spring").ok(),
      Some(OverviewEasing::Spring(SpringParams::default()))
    );
    let bouncy = read("spring(0.6, 300, 0.001)").ok();
    let Some(bouncy @ OverviewEasing::Spring(spring)) = bouncy else {
      panic!("a spring should read as one");
    };
    assert_eq!(bouncy.curve(), OverviewCurve::Spring(spring));
    assert!(spring.can_overshoot());
    assert_eq!(
      serde_yaml::to_value(bouncy).ok(),
      Some(serde_yaml::Value::from("spring(0.6, 300, 0.001)"))
    );
    assert!(read("spring(stiffness=0)").is_err());
    assert_eq!(
      read("snappy").ok(),
      Some(OverviewEasing::Preset(OverviewEasingPreset::Snappy))
    );
  }

  #[test]
  fn window_looks_are_kept_within_their_ranges() {
    let windows = OverviewCardWindows {
      gap: 90.0,
      corner_radius: Some(f32::NAN),
      badge_size: 2.0,
      ..OverviewCardWindows::default()
    };
    assert!((windows.clamped_gap() - 24.0).abs() < f32::EPSILON);
    assert_eq!(windows.clamped_corner_radius(), None);
    assert!((windows.clamped_badge_size() - 16.0).abs() < f32::EPSILON);
    assert!(!windows.has_badge());
    let read = serde_yaml::from_str::<OverviewCardWindows>(
      "{ corner_radius: 60, titles: true, badge_position: top }",
    );
    let Ok(read) = read else {
      panic!("window looks should read");
    };
    assert_eq!(read.clamped_corner_radius(), Some(48.0));
    assert!(read.has_badge());
    assert_eq!(read.badge_position, OverviewBadgePosition::Top);
  }
}
