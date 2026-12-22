//! Every setting the overview's settings panel changes: where it is in
//! the config, what it does, when it does anything, and the values it
//! steps through.
//!
//! Values pass through as JSON, which YAML reads as it is: each is read
//! and written through its field's own serde, so the panel can't put in
//! a value the config wouldn't load.

use serde_json::Value;
use wm_common::{HotCorner, OverviewConfig};
use wm_platform::{
  Color, OverviewExposeStyle, OverviewSearchMisses, OverviewTransition,
};

/// Reads a setting's value out of what has it.
pub(super) type Get<T> = fn(&T) -> Value;

/// Writes a setting's value into what has it.
pub(super) type Set<T> = fn(&mut T, Value) -> anyhow::Result<()>;

/// Why a setting does nothing with what has it as it is, if it doesn't.
pub(super) type Inert<T> = fn(&T) -> Option<&'static str>;

/// A setting the panel lists, of `T`.
pub(super) struct Setting<T: 'static> {
  /// Its keys within `T`, joined with dots, e.g. `look.corner_radius`.
  pub key: &'static str,

  pub help: &'static str,

  /// Settings listed under the same title.
  pub group: Group,

  pub kind: Kind,
  pub get: Get<T>,
  pub set: Set<T>,

  /// Why it does nothing with `T` as it is, if it doesn't, e.g. columns
  /// without rows. The panel dims it and says why.
  pub inert: Inert<T>,
}

/// What a setting is about, which the panel lists it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
  Cards,
  Expose,
  Motion,
  Overview,
  Search,
  Look,
}

impl Group {
  pub const ALL: [Self; 6] = [
    Self::Cards,
    Self::Expose,
    Self::Motion,
    Self::Overview,
    Self::Search,
    Self::Look,
  ];

  pub fn title(self) -> &'static str {
    match self {
      Self::Cards => "Cards",
      Self::Expose => "Exposé",
      Self::Motion => "Motion",
      Self::Overview => "Overview",
      Self::Search => "Search",
      Self::Look => "Look",
    }
  }
}

/// How a setting's value steps.
pub(super) enum Kind {
  /// A number from `min` to `max` on a grid of `step`, shown in `unit`.
  Number {
    min: f64,
    max: f64,
    step: f64,
    unit: Unit,
  },

  /// One of `options`, written as JSON, e.g. `"grid"` or `null`; `null`
  /// shows as `unset`. Values written otherwise in the config still show,
  /// as they are.
  Choice {
    options: &'static [&'static str],
    unset: &'static str,
  },

  /// A color, as `Choice` but shown with a swatch: of `live` when it is
  /// one the open overview resolved, e.g. from `"accent"`.
  Color {
    options: &'static [&'static str],
    unset: &'static str,
    live: Option<Live>,
  },
}

/// A color the open overview resolved from its setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Live {
  Accent,
}

/// What a number counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
  Pixels,
  Milliseconds,
  Degrees,
  None,
}

impl Unit {
  pub fn suffix(self) -> &'static str {
    match self {
      Self::Pixels => " px",
      Self::Milliseconds => " ms",
      Self::Degrees => "\u{b0}",
      Self::None => "",
    }
  }
}

/// Reads and writes `$field` of what it is given, through its own serde.
macro_rules! field {
  ($($field:ident).+) => {
    (
      |of| serde_json::to_value(&of.$($field).+).unwrap_or(Value::Null),
      |of, value| {
        of.$($field).+ = serde_json::from_value(value)?;
        Ok(())
      },
    )
  };
}

/// Reads and writes `$field`, a `Color`, as the hex the config writes.
macro_rules! color_field {
  ($($field:ident).+) => {
    (
      |of| Value::String(hex(of.$($field).+)),
      |of, value| {
        of.$($field).+ = serde_json::from_value::<Color>(value)?;
        Ok(())
      },
    )
  };
}

/// Reads and writes `$field`, an optional `Color`, as the hex the config
/// writes, or `null`.
macro_rules! optional_color_field {
  ($($field:ident).+) => {
    (
      |of| of.$($field).+.map_or(Value::Null, |color| Value::String(hex(color))),
      |of, value| {
        of.$($field).+ = serde_json::from_value::<Option<Color>>(value)?;
        Ok(())
      },
    )
  };
}

/// A setting of `T`, read and written by `access`.
const fn setting<T>(
  key: &'static str,
  group: Group,
  kind: Kind,
  access: (Get<T>, Set<T>),
  inert: Inert<T>,
  help: &'static str,
) -> Setting<T> {
  Setting {
    key,
    help,
    group,
    kind,
    get: access.0,
    set: access.1,
    inert,
  }
}

const fn number(min: f64, max: f64, step: f64, unit: Unit) -> Kind {
  Kind::Number {
    min,
    max,
    step,
    unit,
  }
}

const fn choice(options: &'static [&'static str]) -> Kind {
  Kind::Choice { options, unset: "" }
}

fn never<T>(_: &T) -> Option<&'static str> {
  None
}

/// `#rrggbbaa`, as the config writes colors.
pub(super) fn hex(color: Color) -> String {
  format!(
    "#{:02x}{:02x}{:02x}{:02x}",
    color.r, color.g, color.b, color.a
  )
}

/// The overview's settings, as `overview` has them.
pub(super) static SETTINGS: &[Setting<OverviewConfig>] = &[
  setting(
    "margin",
    Group::Cards,
    number(0.0, 300.0, 8.0, Unit::Pixels),
    field!(margin),
    never,
    "Space kept free along the screen's edges.",
  ),
  setting(
    "dim",
    Group::Cards,
    number(0.0, 1.0, 0.05, Unit::None),
    field!(dim),
    never,
    "How dark the wallpaper behind the cards turns.",
  ),
  setting(
    "selection_dim",
    Group::Cards,
    number(0.0, 0.8, 0.02, Unit::None),
    field!(selection_dim),
    never,
    "How dark the other cards turn while one is selected; 0 for not at \
     all.",
  ),
  setting(
    "transition",
    Group::Motion,
    choice(&["\"zoom\"", "\"fade\"", "\"rise\"", "\"none\""]),
    field!(transition),
    never,
    "How the overview comes in and goes: the desktop zooming into its \
     card, the cards fading in or rising from below, or at once.",
  ),
  setting(
    "open.stagger_ms",
    Group::Motion,
    number(0.0, 200.0, 5.0, Unit::Milliseconds),
    field!(open.stagger_ms),
    no_transition,
    "Between one card's start and the next's as the overview opens.",
  ),
  setting(
    "open.order",
    Group::Motion,
    choice(STAGGER_ORDERS),
    field!(open.order),
    unstaggered_open,
    "The order cards come in, one after another.",
  ),
  setting(
    "close.stagger_ms",
    Group::Motion,
    number(0.0, 200.0, 5.0, Unit::Milliseconds),
    field!(close.stagger_ms),
    no_transition,
    "Between one card's start and the next's as the overview closes.",
  ),
  setting(
    "close.order",
    Group::Motion,
    choice(STAGGER_ORDERS),
    field!(close.order),
    unstaggered_close,
    "The order cards go, one after another.",
  ),
  setting(
    "easing",
    Group::Motion,
    choice(EASINGS),
    field!(easing),
    never,
    "The curve motions ease along: a soft start and long settle, most of \
     the way at once, slow at both ends, even, a spring that settles \
     without overshooting, or one that bounces. The config also takes a \
     curve's [x1, y1, x2, y2] or any spring(damping_ratio, stiffness, \
     epsilon).",
  ),
  setting(
    "duration_ms",
    Group::Motion,
    number(0.0, 1500.0, 20.0, Unit::Milliseconds),
    field!(duration_ms),
    never,
    "Length of the overview's motions, unless open, close or moves take \
     their own; 0 for none. A spring takes as long as it settles in.",
  ),
  setting(
    "open.duration_ms",
    Group::Motion,
    STAGE_DURATIONS,
    field!(open.duration_ms),
    never,
    "Length of the opening, in milliseconds; unset for duration_ms.",
  ),
  setting(
    "open.easing",
    Group::Motion,
    STAGE_EASINGS,
    field!(open.easing),
    never,
    "The curve the opening eases along; unset for easing.",
  ),
  setting(
    "close.duration_ms",
    Group::Motion,
    STAGE_DURATIONS,
    field!(close.duration_ms),
    never,
    "Length of the closing, in milliseconds; unset for duration_ms.",
  ),
  setting(
    "close.easing",
    Group::Motion,
    STAGE_EASINGS,
    field!(close.easing),
    never,
    "The curve the closing eases along; unset for easing.",
  ),
  setting(
    "moves.duration_ms",
    Group::Motion,
    STAGE_DURATIONS,
    field!(moves.duration_ms),
    never,
    "Length of moves within the open overview, as cards are selected, \
     hovered or searched; unset for duration_ms.",
  ),
  setting(
    "moves.easing",
    Group::Motion,
    STAGE_EASINGS,
    field!(moves.easing),
    never,
    "The curve moves within the open overview ease along; unset for \
     easing.",
  ),
  setting(
    "show_labels",
    Group::Cards,
    choice(&["true", "false"]),
    field!(show_labels),
    never,
    "Whether each card has its workspace's name under it.",
  ),
  setting(
    "label_size",
    Group::Cards,
    number(8.0, 40.0, 1.0, Unit::Pixels),
    field!(label_size),
    |overview| (!overview.show_labels).then_some("Only with show_labels."),
    "Height of a workspace's name under its card.",
  ),
  setting(
    "label_position",
    Group::Cards,
    choice(&[
      "\"below\"",
      "\"above\"",
      "\"inside_top\"",
      "\"inside_bottom\"",
    ]),
    field!(label_position),
    |overview| (!overview.show_labels).then_some("Only with show_labels."),
    "Where a workspace's name goes: under or over its card, or on it, \
     along its top or bottom.",
  ),
  setting(
    "windows.previews",
    Group::Cards,
    choice(&["true", "false"]),
    field!(windows.previews),
    never,
    "Whether windows on a card show what they show, or plain tiles; tiles \
     suit icons and titles.",
  ),
  setting(
    "windows.minimized",
    Group::Cards,
    choice(&["\"search\"", "\"always\"", "\"hidden\""]),
    field!(windows.minimized),
    never,
    "When minimized windows show on their cards, as tiles with their icon \
     and title: while a search finds them, always, or never.",
  ),
  setting(
    "windows.gap",
    Group::Cards,
    number(0.0, 24.0, 2.0, Unit::Pixels),
    field!(windows.gap),
    never,
    "Space each window on a card gives up all round, so windows that touch \
     on the desktop stand apart.",
  ),
  setting(
    "windows.corner_radius",
    Group::Cards,
    Kind::Choice {
      options: &["null", "0", "4", "8", "12", "16", "24"],
      unset: "as Windows",
    },
    field!(windows.corner_radius),
    never,
    "Radius of the windows' corners on a card; unset as Windows rounds \
     them.",
  ),
  setting(
    "windows.icons",
    Group::Cards,
    choice(&["false", "true"]),
    field!(windows.icons),
    never,
    "Whether each window on a card shows its app's icon.",
  ),
  setting(
    "windows.titles",
    Group::Cards,
    choice(&["false", "true"]),
    field!(windows.titles),
    never,
    "Whether each window on a card shows its title.",
  ),
  setting(
    "windows.badge_size",
    Group::Cards,
    number(16.0, 64.0, 2.0, Unit::Pixels),
    field!(windows.badge_size),
    no_badge,
    "Height of a window's icon and title badge.",
  ),
  setting(
    "windows.badge_position",
    Group::Cards,
    choice(&["\"bottom\"", "\"middle\"", "\"top\""]),
    field!(windows.badge_position),
    no_badge,
    "Where on its window the badge goes.",
  ),
  setting(
    "windows.expose.style",
    Group::Expose,
    choice(&["\"off\"","\"cluster\"","\"grid\"","\"rows\""]),
    field!(windows.expose.style),
    never,
    "Spreads a card's windows side by side: each about where it sits, in even cells, or in rows as tall as each other.",
  ),
  setting(
    "windows.expose.cards",
    Group::Expose,
    choice(&["\"all\"","\"selected\""]),
    field!(windows.expose.cards),
    no_expose,
    "Whether every card spreads its windows, or the selected one alone.",
  ),
  setting(
    "windows.expose.gap",
    Group::Expose,
    number(0.0, 120.0, 4.0, Unit::Pixels),
    field!(windows.expose.gap),
    no_expose,
    "Space between spread windows.",
  ),
  setting(
    "windows.expose.max_size",
    Group::Expose,
    number(0.3, 1.0, 0.02, Unit::None),
    field!(windows.expose.max_size),
    no_expose,
    "The part of its card the spread windows take at most.",
  ),
  setting(
    "windows.expose.small_window_boost",
    Group::Expose,
    number(0.0, 0.6, 0.1, Unit::None),
    field!(windows.expose.small_window_boost),
    |overview| {
      (overview.windows.expose.style != OverviewExposeStyle::Cluster)
        .then_some("Only with windows.expose.style: cluster.")
    },
    "How much small windows grow against large ones; 0 for not at all.",
  ),
  setting(
    "windows.expose.stack_tabs",
    Group::Expose,
    choice(&["false", "true"]),
    field!(windows.expose.stack_tabs),
    no_expose,
    "Whether a stack's hidden tabs show too, each as a window.",
  ),
  setting(
    "windows.expose.lift",
    Group::Expose,
    number(0.0, 0.3, 0.01, Unit::None),
    field!(windows.expose.lift),
    no_expose,
    "How much the selected window grows; 0 for not at all.",
  ),
  setting(
    "windows.expose.arrow_keys",
    Group::Expose,
    choice(&["\"windows\"","\"cards\""]),
    field!(windows.expose.arrow_keys),
    no_expose,
    "Whether the arrow keys go through the spread windows, or only the cards.",
  ),
  setting(
    "windows.expose.motion",
    Group::Expose,
    choice(&["\"smooth\"","\"snappy\"","\"bouncy\"","\"none\""]),
    field!(windows.expose.motion),
    no_expose,
    "How windows move to their places as those change.",
  ),
  setting(
    "windows.expose.search",
    Group::Expose,
    choice(&["\"gather\"","\"stay\""]),
    field!(windows.expose.search),
    no_expose,
    "Whether the windows a search finds spread over the card anew, or stay where they are.",
  ),
  setting(
    "windows.expose.miss_scale",
    Group::Expose,
    number(0.0, 1.0, 0.05, Unit::None),
    field!(windows.expose.miss_scale),
    no_expose,
    "The size a search's misses shrink to as they fade; 1 for no change.",
  ),
  setting(
    "card_scale",
    Group::Cards,
    number(0.5, 2.0, 0.05, Unit::None),
    field!(card_scale),
    never,
    "How large the cards are, times the layout's card_size.",
  ),
  setting(
    "lean",
    Group::Cards,
    number(0.0, 15.0, 1.0, Unit::Degrees),
    field!(lean),
    never,
    "How far the card under the cursor leans toward it; 0 for not at all.",
  ),
  setting(
    "area",
    Group::Overview,
    choice(&["\"monitor\"", "\"work_area\""]),
    field!(area),
    never,
    "What it covers of each monitor: all of it, or the working area the \
     windows tile in, leaving app bars, the taskbar and a dock on show.",
  ),
  setting(
    "hot_corner.corner",
    Group::Overview,
    choice(&[
      "\"none\"",
      "\"top_left\"",
      "\"top_right\"",
      "\"bottom_left\"",
      "\"bottom_right\"",
    ]),
    field!(hot_corner.corner),
    never,
    "A monitor corner that opens the overview when the cursor rests in \
     it.",
  ),
  setting(
    "hot_corner.delay_ms",
    Group::Overview,
    number(0.0, 2000.0, 50.0, Unit::Milliseconds),
    field!(hot_corner.delay_ms),
    |overview| {
      (overview.hot_corner.corner == HotCorner::None)
        .then_some("Only with a hot corner.")
    },
    "How long the cursor rests in the corner first.",
  ),
  setting(
    "search.position",
    Group::Search,
    choice(&["\"top\"", "\"middle\"", "\"bottom\""]),
    field!(search.position),
    never,
    "Where the search box sits: above the cards, over their middle, or \
     below them.",
  ),
  setting(
    "search.text_size",
    Group::Search,
    Kind::Choice {
      options: &["null", "12", "15", "18", "22", "28", "36"],
      unset: "as labels",
    },
    field!(search.text_size),
    never,
    "Height of the search box's text; unset for the cards' label_size.",
  ),
  setting(
    "search.corner_radius",
    Group::Search,
    Kind::Choice {
      options: &["null", "0", "4", "8", "12"],
      unset: "round",
    },
    field!(search.corner_radius),
    never,
    "Rounding of the search box; unset for round ends.",
  ),
  setting(
    "search.match",
    Group::Search,
    choice(&[
      "[\"title\",\"app\",\"workspace\"]",
      "[\"title\",\"app\"]",
      "[\"title\"]",
      "[\"app\"]",
      "[\"workspace\"]",
    ]),
    field!(search.fields),
    never,
    "What typing looks through: window titles, app names and workspace \
     names.",
  ),
  setting(
    "search.gather",
    Group::Search,
    choice(&["false", "true"]),
    field!(search.gather),
    never,
    "Whether the cards with hits close up, laid out as if alone, and \
     the rest go.",
  ),
  setting(
    "search.fuzzy",
    Group::Search,
    choice(&["false", "true"]),
    field!(search.fuzzy),
    never,
    "Whether a word also matches its letters in order with others between, \
     e.g. vsc in Visual Studio Code.",
  ),
  setting(
    "search.misses",
    Group::Search,
    choice(&["\"dim\"", "\"hide\"", "\"none\""]),
    field!(search.misses),
    never,
    "How the windows a search misses look: greyed and faded, gone, or as \
     they are.",
  ),
  setting(
    "search.miss_opacity",
    Group::Search,
    number(0.0, 1.0, 0.05, Unit::None),
    field!(search.miss_opacity),
    |overview| {
      (overview.search.misses != OverviewSearchMisses::Dim)
        .then_some("Only with misses: dim.")
    },
    "How opaque a dimmed miss stays.",
  ),
  setting(
    "search.empty_card_dim",
    Group::Search,
    number(0.0, 0.9, 0.05, Unit::None),
    field!(search.empty_card_dim),
    never,
    "How dark a card with no matching window turns.",
  ),
  setting(
    "search.hit_outline",
    Group::Search,
    number(0.0, 12.0, 1.0, Unit::Pixels),
    field!(search.hit_outline),
    never,
    "Thickness of the line round each window a search finds; 0 for none.",
  ),
  setting(
    "search.hit_color",
    Group::Search,
    Kind::Color {
      options: &[
        "null",
        "\"#ffffffff\"",
        "\"#89b4faff\"",
        "\"#cba6f7ff\"",
        "\"#a6e3a1ff\"",
        "\"#f9e2afff\"",
      ],
      unset: "accent",
      live: None,
    },
    optional_color_field!(search.hit_color),
    |overview| {
      (overview.search.clamped_hit_outline() <= 0.0)
        .then_some("Only with search.hit_outline above 0.")
    },
    "Color of the line round what a search finds; unset for \
     colors.accent.",
  ),
  setting(
    "search.no_match_color",
    Group::Search,
    Kind::Color {
      options: &[
        "\"#f38ba8ff\"",
        "\"#ff5f57ff\"",
        "\"#fab387ff\"",
        "\"#f9e2afff\"",
        "\"#ffffffb3\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(search.no_match_color),
    never,
    "The search box's text while it finds nothing.",
  ),
  setting(
    "search.shake",
    Group::Search,
    choice(&["false", "true"]),
    field!(search.shake),
    never,
    "Whether the search box shakes as what you type finds nothing.",
  ),
  setting(
    "look.corner_radius",
    Group::Look,
    number(0.0, 40.0, 1.0, Unit::Pixels),
    field!(look.corner_radius),
    never,
    "Rounding of the cards; 0 for square.",
  ),
  setting(
    "look.font_family",
    Group::Look,
    choice(&[
      "\"Segoe UI Variable Text\"",
      "\"Segoe UI Variable Display\"",
      "\"Segoe UI\"",
      "\"Bahnschrift\"",
      "\"Cascadia Code\"",
      "\"Consolas\"",
      "\"Arial\"",
    ]),
    field!(look.font_family),
    never,
    "Font of the overview's text; Segoe UI where it isn't installed.",
  ),
  setting(
    "look.colors.accent",
    Group::Look,
    Kind::Color {
      options: &[
        "null",
        "\"accent\"",
        "\"#89b4faff\"",
        "\"#cba6f7ff\"",
        "\"#f5c2e7ff\"",
        "\"#a6e3a1ff\"",
        "\"#94e2d5ff\"",
        "\"#f9e2afff\"",
        "\"#fab387ff\"",
        "\"#f38ba8ff\"",
        "\"#ffffffff\"",
      ],
      unset: "border color",
      live: Some(Live::Accent),
    },
    field!(look.colors.accent),
    never,
    "Highlights of the settings panel and search: the focused window's \
     border color, the Windows accent color, or any color.",
  ),
  setting(
    "look.colors.card",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#1c1c20e6\"",
        "\"#11111bcc\"",
        "\"#1e1e2ef2\"",
        "\"#2a2a30d9\"",
        "\"#000000a6\"",
        "\"#ffffff26\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.card),
    never,
    "The settings panel.",
  ),
  setting(
    "look.colors.surface",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#2a2a30ff\"",
        "\"#202024ff\"",
        "\"#313244ff\"",
        "\"#3a3a42ff\"",
        "\"#45475aff\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.surface),
    never,
    "Behind a window without a picture yet, and the search box.",
  ),
  setting(
    "look.colors.text",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#f2f2f5ff\"",
        "\"#ffffffff\"",
        "\"#cdd6f4ff\"",
        "\"#e6e6e6ff\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.text),
    never,
    "Text.",
  ),
  setting(
    "look.colors.subtext",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#b4b4bcff\"",
        "\"#a6adc8ff\"",
        "\"#9399b2ff\"",
        "\"#ffffffb3\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.subtext),
    never,
    "Secondary text, e.g. the search's hit count.",
  ),
  setting(
    "look.colors.label",
    Group::Look,
    Kind::Color {
      options: &["null", "\"#ffffffff\"", "\"#ffffffb3\"", "\"#cdd6f4ff\""],
      unset: "as text",
      live: None,
    },
    optional_color_field!(look.colors.label),
    never,
    "The cards' names; unset for text.",
  ),
  setting(
    "look.outline.width",
    Group::Look,
    number(0.0, 12.0, 1.0, Unit::Pixels),
    field!(look.outline.width),
    never,
    "Thickness of the line round the selected card; 0 for none.",
  ),
  setting(
    "look.outline.color",
    Group::Look,
    Kind::Color {
      options: &[
        "null",
        "\"#ffffffff\"",
        "\"#89b4faff\"",
        "\"#cba6f7ff\"",
        "\"#a6e3a1ff\"",
        "\"#f38ba8ff\"",
      ],
      unset: "accent",
      live: None,
    },
    optional_color_field!(look.outline.color),
    |overview| {
      (overview.look.outline.clamped_width() <= 0.0)
        .then_some("Only with look.outline.width above 0.")
    },
    "Color of the selected card's line; unset for colors.accent.",
  ),
  setting(
    "look.shadow.opacity",
    Group::Look,
    number(0.0, 1.0, 0.05, Unit::None),
    field!(look.shadow.opacity),
    never,
    "How dark the shadow under each card is; 0 for none.",
  ),
  setting(
    "look.shadow.blur",
    Group::Look,
    number(0.0, 80.0, 4.0, Unit::Pixels),
    field!(look.shadow.blur),
    no_shadow,
    "How far the shadow spreads.",
  ),
  setting(
    "look.backdrop.blur",
    Group::Look,
    number(0.0, 100.0, 5.0, Unit::Pixels),
    field!(look.backdrop.blur),
    |overview| {
      overview
        .look
        .backdrop
        .color
        .is_some()
        .then_some("Not with look.backdrop.color.")
    },
    "How much the wallpaper behind the cards blurs; 0 for sharp.",
  ),
  setting(
    "look.backdrop.color",
    Group::Look,
    Kind::Color {
      options: &[
        "null",
        "\"#11111bff\"",
        "\"#1e1e2eff\"",
        "\"#000000ff\"",
        "\"#303446ff\"",
      ],
      unset: "wallpaper",
      live: None,
    },
    optional_color_field!(look.backdrop.color),
    never,
    "A color behind the cards in place of the wallpaper; unset for the \
     wallpaper.",
  ),
  setting(
    "look.panel.color",
    Group::Look,
    Kind::Color {
      options: &[
        "null",
        "\"#1c1c20b3\"",
        "\"#11111bcc\"",
        "\"#ffffff1a\"",
        "\"#00000080\"",
      ],
      unset: "none",
      live: None,
    },
    optional_color_field!(look.panel.color),
    never,
    "A rounded panel under the cards, round them all; unset for none.",
  ),
  setting(
    "look.panel.padding",
    Group::Look,
    number(0.0, 120.0, 4.0, Unit::Pixels),
    field!(look.panel.padding),
    no_panel,
    "Space between the panel's edges and the cards.",
  ),
  setting(
    "look.panel.corner_radius",
    Group::Look,
    number(0.0, 64.0, 2.0, Unit::Pixels),
    field!(look.panel.corner_radius),
    |overview| {
      overview
        .look
        .panel
        .color
        .is_none()
        .then_some("Only with look.panel.color.")
    },
    "Rounding of the panel.",
  ),
  setting(
    "look.panel.header",
    Group::Look,
    choice(&["false", "true"]),
    field!(look.panel.header),
    never,
    "Whether the panel's top shows the selected window's title, or the \
     selected workspace's name.",
  ),
  setting(
    "look.panel.header_size",
    Group::Look,
    number(8.0, 40.0, 1.0, Unit::Pixels),
    field!(look.panel.header_size),
    |overview| {
      (!overview.look.panel.header).then_some("Only with look.panel.header.")
    },
    "Height of the header's text.",
  ),
];

/// The orders cards can open and close in, as the config writes them.
/// The easings F2 goes round: four curves and two springs.
const EASINGS: &[&str] = &[
  "\"smooth\"",
  "\"snappy\"",
  "\"gentle\"",
  "\"linear\"",
  "\"spring\"",
  "\"spring(0.6, 300, 0.001)\"",
];

/// A stage's own length, unset for the cards' `duration_ms`.
const STAGE_DURATIONS: Kind = Kind::Choice {
  options: &["null", "120", "200", "280", "380", "500", "700"],
  unset: "as duration_ms",
};

/// A stage's own easing, unset for the cards' `easing`.
const STAGE_EASINGS: Kind = Kind::Choice {
  options: &[
    "null",
    "\"smooth\"",
    "\"snappy\"",
    "\"gentle\"",
    "\"linear\"",
    "\"spring\"",
    "\"spring(0.6, 300, 0.001)\"",
  ],
  unset: "as easing",
};

const STAGGER_ORDERS: &[&str] = &[
  "\"from_selected\"",
  "\"to_selected\"",
  "\"left_to_right\"",
  "\"right_to_left\"",
  "\"top_to_bottom\"",
  "\"bottom_to_top\"",
  "\"random\"",
];

fn no_transition(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.transition == OverviewTransition::None)
    .then_some("Not with transition: none.")
}

fn unstaggered_open(overview: &OverviewConfig) -> Option<&'static str> {
  no_transition(overview).or_else(|| {
    (overview.open.stagger_ms == 0)
      .then_some("Only with open.stagger_ms above 0.")
  })
}

fn no_shadow(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.look.shadow.clamped_opacity() <= 0.0)
    .then_some("Only with look.shadow.opacity above 0.")
}

fn no_panel(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.look.panel.color.is_none() && !overview.look.panel.header)
    .then_some("Only with look.panel.color or look.panel.header.")
}

fn no_expose(overview: &OverviewConfig) -> Option<&'static str> {
  (!overview.windows.expose.is_on())
    .then_some("Not with windows.expose.style: off.")
}

fn no_badge(overview: &OverviewConfig) -> Option<&'static str> {
  (!overview.windows.has_badge())
    .then_some("Only with windows.icons or windows.titles.")
}

fn unstaggered_close(overview: &OverviewConfig) -> Option<&'static str> {
  no_transition(overview).or_else(|| {
    (overview.close.stagger_ms == 0)
      .then_some("Only with close.stagger_ms above 0.")
  })
}
