//! Every setting the overview's settings panel changes: where it is in
//! the config, what it does, when it does anything, and the values it
//! steps through.
//!
//! Values pass through as JSON, which YAML reads as it is: each is read
//! and written through its field's own serde, so the panel can't put in
//! a value the config wouldn't load.

use serde_json::Value;
use wm_common::{OverviewConfig, OverviewEngine};
use wm_platform::{
  Color, OverviewExposeArrange, OverviewExposeSearch,
  OverviewExposeSearchScope, OverviewLayout, OverviewWallpaperStyle,
  OverviewWindowHighlightStyle, OverviewWindows, OverviewWorkspaces,
};

/// Reads a setting's value out of what has it.
pub(super) type Get<T> = fn(&T) -> Value;

/// Writes a setting's value into what has it.
pub(super) type Set<T> = fn(&mut T, Value) -> anyhow::Result<()>;

/// Why a setting does nothing with what has it as it is, if it doesn't.
pub(super) type Inert<T> = fn(&T) -> Option<&'static str>;

/// What an unset number shows as, and what it takes then.
pub(super) type Unset<T> = (&'static str, fn(&T) -> f64);

/// A setting the panel lists, of `T`: a layout's or the overview's.
pub(super) struct Setting<T: 'static> {
  /// Its keys within `T`, joined with dots, e.g. `look.corner_radius`.
  pub key: &'static str,

  pub help: &'static str,

  /// Settings listed under the same title.
  pub group: Group,

  pub kind: Kind<T>,
  pub get: Get<T>,
  pub set: Set<T>,

  /// Why it does nothing with `T` as it is, if it doesn't, e.g. `zoom`
  /// without the workspaces in a list. The panel dims it and says why.
  pub inert: Inert<T>,
}

/// What a setting is about, which the panel lists it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
  Layout,
  Overview,
  Look,
  Wallpaper,
  Animation,
  Effects,
  V2,
}

impl Group {
  pub const GENERAL: [Self; 6] = [
    Self::V2,
    Self::Overview,
    Self::Look,
    Self::Wallpaper,
    Self::Animation,
    Self::Effects,
  ];

  pub fn title(self) -> &'static str {
    match self {
      Self::Layout => "Layout",
      Self::Overview => "Overview",
      Self::Look => "Look",
      Self::Wallpaper => "Wallpaper",
      Self::Animation => "Animation",
      Self::Effects => "Effects",
      Self::V2 => "Overview v2",
    }
  }

  /// Whether the panel lists it while `engine` opens: v2 has settings of
  /// its own, and shares only the overview's and the look's.
  pub fn is_listed(self, engine: OverviewEngine) -> bool {
    match self {
      Self::Overview | Self::Look => true,
      Self::V2 => engine == OverviewEngine::V2,
      Self::Layout | Self::Wallpaper | Self::Animation | Self::Effects => {
        engine == OverviewEngine::Classic
      }
    }
  }
}

/// How a setting's value steps.
pub(super) enum Kind<T: 'static> {
  /// On or off.
  Toggle,

  /// A number from `min` to `max` on a grid of `step`, shown in `unit`.
  /// With `unset`, `null` is a value too, below `min`, shown as that;
  /// stepping up from it starts at `fallback`.
  Number {
    min: f64,
    max: f64,
    step: f64,
    unit: Unit,
    unset: Option<Unset<T>>,
  },

  /// One of `options`, written as JSON, e.g. `"zoom"` or `null`; `null`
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

  /// One of the overview's layouts, by name.
  LayoutName,
}

/// A color the open overview resolved from its setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Live {
  Accent,
  Frame,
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

/// A setting of `T`, read and written by `access`.
const fn setting<T>(
  key: &'static str,
  group: Group,
  kind: Kind<T>,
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

const fn number<T>(min: f64, max: f64, step: f64, unit: Unit) -> Kind<T> {
  Kind::Number {
    min,
    max,
    step,
    unit,
    unset: None,
  }
}

const fn choice<T>(options: &'static [&'static str]) -> Kind<T> {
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

fn needs_edge(layout: &OverviewLayout) -> Option<&'static str> {
  (layout.workspaces.is_list()
    || layout.workspaces == OverviewWorkspaces::Hidden)
    .then_some("Only with the workspaces along an edge.")
}

fn needs_list(layout: &OverviewLayout) -> Option<&'static str> {
  (!layout.workspaces.is_list()).then_some(
    "Only with the workspaces in a vertical or horizontal list, or a \
     grid.",
  )
}

/// Inert unless the workspaces scroll past in a vertical or horizontal
/// list, whose selected one shows at a size of its own.
fn needs_stack(layout: &OverviewLayout) -> Option<&'static str> {
  (!layout.workspaces.is_list()
    || layout.workspaces == OverviewWorkspaces::Grid)
    .then_some(
      "Only with the workspaces in a vertical or horizontal list.",
    )
}

fn needs_grid(layout: &OverviewLayout) -> Option<&'static str> {
  (layout.workspaces != OverviewWorkspaces::Grid)
    .then_some("Only with the workspaces in a grid.")
}

/// Inert while the selected workspace's windows stay on its card: in a
/// list, unless they spread.
fn needs_scene(layout: &OverviewLayout) -> Option<&'static str> {
  (layout.workspaces.is_list()
    && layout.windows == OverviewWindows::Normal)
    .then_some("In a list, only with windows: spread.")
}

/// Inert unless windows spread: by the layout, or by a search that
/// spreads its matches or gathers every workspace's.
fn needs_spreading(layout: &OverviewLayout) -> Option<&'static str> {
  needs_scene(layout).or_else(|| {
    let spreads = layout.windows == OverviewWindows::Spread
      || layout.search_style == OverviewExposeSearch::Spread
      || layout.search_scope == OverviewExposeSearchScope::All;
    (!spreads).then_some(
      "Only while windows spread: windows: spread, or a search_style: \
       spread search.",
    )
  })
}

/// Inert unless the selected workspace shows large, as laid out.
fn needs_normal_scene(layout: &OverviewLayout) -> Option<&'static str> {
  if layout.workspaces.is_list() {
    Some("Not in a list, which shows each strip whole.")
  } else {
    (layout.windows == OverviewWindows::Spread)
      .then_some("Only with windows: normal.")
  }
}

/// Easings offered for the open, close and search.
const EASINGS: &[&str] = &[
  "\"spring(1, 1400)\"",
  "\"spring(1, 1200)\"",
  "\"spring(1, 800)\"",
  "\"spring(0.85, 900)\"",
  "\"spring(0.7, 700)\"",
  "\"snappy\"",
  "\"ease_out_cubic\"",
  "\"ease_in_out_cubic\"",
  "\"ease_out\"",
  "\"linear\"",
];

/// The same, with `null` first: unset, taking another's.
const EASINGS_OR_UNSET: &[&str] = &[
  "null",
  "\"spring(1, 1400)\"",
  "\"spring(1, 1200)\"",
  "\"spring(1, 800)\"",
  "\"spring(0.85, 900)\"",
  "\"spring(0.7, 700)\"",
  "\"snappy\"",
  "\"ease_out_cubic\"",
  "\"ease_in_out_cubic\"",
  "\"ease_out\"",
  "\"linear\"",
];

const PARTICLES: &[&str] = &[
  "\"none\"",
  "\"sparks\"",
  "\"dust\"",
  "\"embers\"",
  "\"confetti\"",
  "\"glints\"",
  "\"bubbles\"",
];

/// Settings of a layout, as `overview.layouts.<name>` has them.
pub(super) static LAYOUT: &[Setting<OverviewLayout>] = &[
  setting(
    "workspaces",
    Group::Layout,
    choice(&[
      "\"top\"",
      "\"bottom\"",
      "\"left\"",
      "\"right\"",
      "\"hidden\"",
      "\"vertical\"",
      "\"horizontal\"",
      "\"grid\"",
    ]),
    field!(workspaces),
    never,
    "Where the workspaces go: previews along an edge, hidden, a \
     vertical or horizontal list of them all at one size, or a grid of \
     them in the middle.",
  ),
  setting(
    "windows",
    Group::Layout,
    choice(&["\"spread\"", "\"normal\""]),
    field!(windows),
    never,
    "spread: side by side at one scale, every tab and minimized window \
     included; in a list, lifted off the selected card. normal: as laid \
     out on screen.",
  ),
  setting(
    "margin",
    Group::Layout,
    number(8.0, 120.0, 4.0, Unit::Pixels),
    field!(margin),
    never,
    "Space kept free along the screen's edges.",
  ),
  setting(
    "open_style",
    Group::Layout,
    choice(&[
      "\"inherit\"",
      "\"zoom\"",
      "\"fade\"",
      "\"none\"",
      "\"cascade\"",
    ]),
    field!(open_style),
    never,
    "This layout's own open and close; inherit takes animation.style. \
     cascade brings the workspaces in one after another. Close and \
     reopen to see it.",
  ),
  setting(
    "workspace_size",
    Group::Layout,
    choice(&["\"small\"", "\"large\""]),
    field!(workspace_size),
    needs_edge,
    "Size of the previews along the edge: a slim strip, or large.",
  ),
  setting(
    "scrolling_strip",
    Group::Layout,
    choice(&["\"visible\"", "\"whole\""]),
    field!(scrolling_strip),
    needs_normal_scene,
    "How much of a scrolling workspace shows large: the columns on \
     screen, or the whole strip scaled to fit.",
  ),
  setting(
    "zoom",
    Group::Layout,
    number(0.2, 0.9, 0.05, Unit::None),
    field!(zoom),
    needs_stack,
    "How large the selected workspace shows, as a part of the screen's \
     width.",
  ),
  setting(
    "workspace_gap",
    Group::Layout,
    number(0.0, 200.0, 4.0, Unit::Pixels),
    field!(workspace_gap),
    needs_list,
    "Space between the workspaces in the list.",
  ),
  setting(
    "workspace_names",
    Group::Layout,
    choice(&["\"beside\"", "\"above\"", "\"below\"", "\"hidden\""]),
    field!(workspace_names),
    needs_list,
    "Where each workspace's name goes.",
  ),
  setting(
    "unselected_opacity",
    Group::Layout,
    number(0.2, 1.0, 0.05, Unit::None),
    field!(unselected_opacity),
    needs_list,
    "Opacity of the workspaces but the selected one.",
  ),
  setting(
    "unselected_scale",
    Group::Layout,
    number(0.7, 1.0, 0.02, Unit::None),
    field!(unselected_scale),
    needs_list,
    "Size of the workspaces but the selected one, against it.",
  ),
  setting(
    "grid_columns",
    Group::Layout,
    number(0.0, 12.0, 1.0, Unit::None),
    field!(grid_columns),
    needs_grid,
    "Columns of the grid; 0 picks however many show the workspaces \
     largest.",
  ),
  setting(
    "arrange",
    Group::Layout,
    choice(&["\"cluster\"", "\"grid\"", "\"rows\""]),
    field!(arrange),
    needs_spreading,
    "cluster: one group, each window about where it sits. grid: even \
     cells in reading order. rows: as GNOME's overview has them.",
  ),
  setting(
    "window_gap",
    Group::Layout,
    number(0.0, 96.0, 4.0, Unit::Pixels),
    field!(window_gap),
    needs_spreading,
    "Least space between the windows.",
  ),
  setting(
    "max_size",
    Group::Layout,
    number(0.6, 1.0, 0.02, Unit::None),
    field!(max_size),
    needs_spreading,
    "Most of the room's width and height the windows take together.",
  ),
  setting(
    "grow_small_windows",
    Group::Layout,
    number(0.0, 0.6, 0.05, Unit::None),
    field!(grow_small_windows),
    |layout| {
      needs_spreading(layout).or_else(|| {
        (layout.arrange != OverviewExposeArrange::Cluster)
          .then_some("Only with arrange: cluster.")
      })
    },
    "How much the cluster grows small windows against large ones.",
  ),
  setting(
    "rows_below",
    Group::Layout,
    number(0.0, 0.7, 0.05, Unit::None),
    field!(rows_below),
    |layout| {
      needs_spreading(layout).or_else(|| {
        (layout.arrange == OverviewExposeArrange::Rows)
          .then_some("Not with arrange: rows, which always has rows.")
      })
    },
    "Window scale under which a crowded workspace switches to rows; 0 \
     never does.",
  ),
  setting(
    "window_titles",
    Group::Layout,
    choice(&["\"hover\"", "\"always\""]),
    field!(window_titles),
    needs_scene,
    "Title of the picked window only, or of every window.",
  ),
  setting(
    "app_icons",
    Group::Layout,
    Kind::Toggle,
    field!(app_icons),
    needs_scene,
    "Each window's app icon, large in its middle.",
  ),
  setting(
    "minimized_windows",
    Group::Layout,
    choice(&["\"inline\"", "\"shelf\""]),
    field!(minimized_windows),
    needs_scene,
    "Minimized windows with spread windows (laid-out ones leave them \
     out), or on a shelf of small previews along the bottom.",
  ),
  setting(
    "search_style",
    Group::Layout,
    choice(&["\"spread\"", "\"dim\"", "\"shelf\""]),
    field!(search_style),
    needs_scene,
    "How a search shows: the matches spread out alone, the rest dimmed, \
     or the rest on a shelf. Type a search before opening this panel.",
  ),
  setting(
    "search_scope",
    Group::Layout,
    choice(&["\"workspace\"", "\"all\""]),
    field!(search_scope),
    needs_scene,
    "Search the selected workspace's windows, or gather every \
     workspace's matches on the monitor, spread, in its room.",
  ),
  setting(
    "letter_hints",
    Group::Layout,
    choice(&["\"off\"", "\"alt\""]),
    field!(letter_hints),
    needs_scene,
    "alt shows a letter on each window while Alt is held; Alt and the \
     letter picks it.",
  ),
  setting(
    "enlarge_key",
    Group::Layout,
    choice(&["\"none\"", "\"ctrl\""]),
    field!(enlarge_key),
    needs_scene,
    "ctrl enlarges the picked window while Ctrl is held.",
  ),
  setting(
    "pick_on_release",
    Group::Layout,
    Kind::Toggle,
    field!(pick_on_release),
    never,
    "Letting go of the modifier of the keybinding that opened the \
     overview picks the selected window, as Alt+Tab does.",
  ),
];

/// Settings of the whole overview, as `overview` has them.
pub(super) static GENERAL: &[Setting<OverviewConfig>] = &[
  setting(
    "engine",
    Group::Overview,
    choice(&["\"classic\"", "\"v2\""]),
    field!(engine),
    never,
    "Which overview opens: the classic one, or v2, being rebuilt on live \
     captures. Takes effect on the next open.",
  ),
  setting(
    "v2.layout",
    Group::V2,
    choice(&["\"grid\"", "\"curve\"", "\"carousel\"", "\"coverflow\""]),
    field!(v2.layout),
    never,
    "How the workspaces' cards are laid out: rows, rows on a curved wall, \
     a turning ring, or a row turned toward the selected card.",
  ),
  setting(
    "v2.grid_columns",
    Group::V2,
    number(0.0, 12.0, 1.0, Unit::None),
    field!(v2.grid_columns),
    needs_v2_rows,
    "Columns of the grid; 0 picks however many show the cards largest.",
  ),
  setting(
    "v2.gap",
    Group::V2,
    number(0.0, 200.0, 4.0, Unit::Pixels),
    field!(v2.gap),
    never,
    "Space between cards.",
  ),
  setting(
    "v2.margin",
    Group::V2,
    number(0.0, 300.0, 8.0, Unit::Pixels),
    field!(v2.margin),
    never,
    "Space kept free along the screen's edges.",
  ),
  setting(
    "v2.dim",
    Group::V2,
    number(0.0, 1.0, 0.05, Unit::None),
    field!(v2.dim),
    never,
    "How dark the wallpaper behind the cards turns.",
  ),
  setting(
    "v2.duration_ms",
    Group::V2,
    number(0.0, 1500.0, 20.0, Unit::Milliseconds),
    field!(v2.duration_ms),
    never,
    "Length of the zoom in and out; 0 for none.",
  ),
  setting(
    "v2.label_size",
    Group::V2,
    number(8.0, 40.0, 1.0, Unit::Pixels),
    field!(v2.label_size),
    never,
    "Height of a workspace's name under its card.",
  ),
  setting(
    "v2.lean",
    Group::V2,
    number(0.0, 15.0, 1.0, Unit::Degrees),
    field!(v2.lean),
    never,
    "How far the card under the cursor leans toward it; 0 for not at all.",
  ),
  setting(
    "layout",
    Group::Overview,
    Kind::LayoutName,
    field!(layout),
    classic_only,
    "The layout toggle-overview opens on.",
  ),
  setting(
    "search_hint",
    Group::Overview,
    Kind::Toggle,
    field!(search_hint),
    classic_only,
    "The \"Type to search\" field along the bottom. Typing searches \
     either way.",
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
      (overview.hot_corner.corner == wm_common::HotCorner::None)
        .then_some("Only with a hot corner.")
    },
    "How long the cursor rests in the corner first.",
  ),
  setting(
    "look.corner_radius",
    Group::Look,
    number(0.0, 40.0, 1.0, Unit::Pixels),
    field!(look.corner_radius),
    never,
    "Rounding of the cards and the framed wallpaper's panel; 0 for \
     square.",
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
    "Rings and highlights: the focused window's border color, the \
     Windows accent color, or any color.",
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
    classic_only,
    "Workspace cards.",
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
    "Hovered cards, and windows without a preview.",
  ),
  setting(
    "look.colors.caption",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#141418c7\"",
        "\"#11111be6\"",
        "\"#1e1e2ecc\"",
        "\"#000000a6\"",
        "\"#00000000\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.caption),
    classic_only,
    "The strip under a window's title.",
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
    "look.colors.search",
    Group::Look,
    Kind::Color {
      options: &[
        "\"#89b4faff\"",
        "\"#f9e2afff\"",
        "\"#a6e3a1ff\"",
        "\"#f5c2e7ff\"",
        "\"#fab387ff\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(look.colors.search),
    classic_only,
    "What matched, in the search results.",
  ),
  setting(
    "look.window_highlight.style",
    Group::Look,
    choice(&["\"ring\"", "\"glow\"", "\"none\""]),
    field!(look.window_highlight.style),
    classic_only,
    "What marks the picked window: a ring, a glow fading out from its \
     edge, or only its title.",
  ),
  setting(
    "look.window_highlight.width",
    Group::Look,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(look.window_highlight.width),
    needs_classic_highlight,
    "The ring's thickness, or the glow's reach.",
  ),
  setting(
    "look.window_highlight.gap",
    Group::Look,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(look.window_highlight.gap),
    needs_classic_highlight,
    "Space between the window and its ring or glow.",
  ),
  setting(
    "wallpaper.style",
    Group::Wallpaper,
    choice(&["\"framed\"", "\"blurred\""]),
    field!(wallpaper.style),
    never,
    "framed: the desktop shrinks onto a rounded panel of sharp \
     wallpaper. blurred: the wallpaper blurred and tinted over the whole \
     screen.",
  ),
  setting(
    "wallpaper.color",
    Group::Wallpaper,
    Kind::Color {
      options: &[
        "\"#141416ff\"",
        "\"accent\"",
        "\"#000000ff\"",
        "\"#11111bff\"",
        "\"#1e1e2eff\"",
        "\"#2a2a30ff\"",
      ],
      unset: "",
      live: Some(Live::Frame),
    },
    field!(wallpaper.color),
    needs_framed,
    "Around the framed panel.",
  ),
  setting(
    "wallpaper.padding",
    Group::Wallpaper,
    number(0.0, 64.0, 2.0, Unit::Pixels),
    field!(wallpaper.padding),
    needs_framed,
    "Wallpaper showing around the windows on the panel.",
  ),
  setting(
    "wallpaper.shadow",
    Group::Wallpaper,
    Kind::Toggle,
    field!(wallpaper.shadow),
    needs_framed,
    "Whether the panel casts a shadow.",
  ),
  setting(
    "wallpaper.blur",
    Group::Wallpaper,
    number(0.0, 120.0, 5.0, Unit::None),
    field!(wallpaper.blur),
    needs_blurred,
    "How blurred the wallpaper is.",
  ),
  setting(
    "wallpaper.tint",
    Group::Wallpaper,
    Kind::Color {
      options: &[
        "\"#00000066\"",
        "\"#00000000\"",
        "\"#00000033\"",
        "\"#00000099\"",
        "\"#000000cc\"",
        "\"#1e1e2e99\"",
      ],
      unset: "",
      live: None,
    },
    color_field!(wallpaper.tint),
    needs_blurred,
    "A color over the blur; its alpha sets how dark.",
  ),
  setting(
    "animation.style",
    Group::Animation,
    choice(&["\"zoom\"", "\"fade\"", "\"none\""]),
    field!(animation.style),
    never,
    "How it opens and closes: zooming out of the workspace on screen, \
     fading, or at once. Close and reopen to see it.",
  ),
  setting(
    "animation.open_easing",
    Group::Animation,
    Kind::Choice {
      options: EASINGS_OR_UNSET,
      unset: "as easing",
    },
    field!(animation.open_easing),
    never,
    "Pace of the open alone; unset opens at easing's.",
  ),
  setting(
    "animation.easing",
    Group::Animation,
    choice(EASINGS),
    field!(animation.easing),
    never,
    "Pace of the open and close. A spring ignores the durations below.",
  ),
  setting(
    "animation.open_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.open_ms),
    never,
    "Length of the open, for a curve; 0 is instant.",
  ),
  setting(
    "animation.close_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.close_ms),
    never,
    "Length of the close, for a curve; 0 is instant.",
  ),
  setting(
    "animation.chrome_from",
    Group::Animation,
    number(0.0, 0.95, 0.05, Unit::None),
    field!(animation.chrome_from),
    never,
    "How far open the zoom is when names and highlights start to fade \
     in.",
  ),
  setting(
    "animation.switch",
    Group::Animation,
    choice(&["\"slide\"", "\"fade\"", "\"miniature\""]),
    field!(animation.switch),
    never,
    "How the workspace shown large changes, with the workspaces on an \
     edge: sliding in, fading, or flying out of its preview. A list's \
     spread windows always fly out of their card.",
  ),
  setting(
    "animation.switch_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.switch_ms),
    never,
    "About how long cards and windows take to move to a new selection \
     or layout.",
  ),
  setting(
    "animation.highlight_ms",
    Group::Animation,
    number(0.0, 600.0, 20.0, Unit::Milliseconds),
    field!(animation.highlight_ms),
    never,
    "How long highlights take to settle on what they mark next.",
  ),
  setting(
    "animation.bounce",
    Group::Animation,
    number(0.0, 0.8, 0.05, Unit::None),
    field!(animation.bounce),
    never,
    "How far cards and windows overshoot before settling.",
  ),
  setting(
    "animation.search_easing",
    Group::Animation,
    Kind::Choice {
      options: EASINGS_OR_UNSET,
      unset: "as a switch",
    },
    field!(animation.search_easing),
    never,
    "Pace of what a search moves as you type; unset moves it as a \
     switch does.",
  ),
  setting(
    "animation.search_ms",
    Group::Animation,
    Kind::Number {
      min: 0.0,
      max: 1000.0,
      step: 20.0,
      unit: Unit::Milliseconds,
      unset: Some(("as switch_ms", |overview| {
        f64::from(overview.animation.switch_ms)
      })),
    },
    field!(animation.search_ms),
    never,
    "Length of what a search moves; unset takes switch_ms.",
  ),
  setting(
    "effects.window_lift",
    Group::Effects,
    number(0.0, 0.15, 0.01, Unit::None),
    field!(effects.window_lift),
    never,
    "How much the picked window grows.",
  ),
  setting(
    "effects.dim",
    Group::Effects,
    number(0.0, 1.0, 0.04, Unit::None),
    field!(effects.dim),
    never,
    "How much other cards dim while one is hovered.",
  ),
  setting(
    "effects.stagger_ms",
    Group::Effects,
    number(0.0, 200.0, 5.0, Unit::Milliseconds),
    field!(effects.stagger_ms),
    never,
    "Delay between cards popping in as it opens; 0 brings them in as \
     one.",
  ),
  setting(
    "effects.glow",
    Group::Effects,
    Kind::Toggle,
    field!(effects.glow),
    never,
    "Accent glow around the selected workspace.",
  ),
  setting(
    "effects.pulse",
    Group::Effects,
    Kind::Toggle,
    field!(effects.pulse),
    |overview| {
      (!overview.effects.glow).then_some("Only with effects.glow on.")
    },
    "The glow slowly breathes; keeps the overview drawing every frame.",
  ),
  setting(
    "effects.ripples",
    Group::Effects,
    Kind::Toggle,
    field!(effects.ripples),
    never,
    "Rings out of a clicked card or one a window lands on.",
  ),
  setting(
    "effects.jelly",
    Group::Effects,
    Kind::Toggle,
    field!(effects.jelly),
    never,
    "A card wobbles as a window lands on it.",
  ),
  setting(
    "effects.lean",
    Group::Effects,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(effects.lean),
    never,
    "How far a hovered card leans toward the cursor.",
  ),
  setting(
    "effects.squash",
    Group::Effects,
    number(0.0, 1.0, 0.1, Unit::None),
    field!(effects.squash),
    never,
    "How much a dragged window stretches with its speed.",
  ),
  setting(
    "effects.trail",
    Group::Effects,
    number(0.0, 8.0, 1.0, Unit::None),
    field!(effects.trail),
    never,
    "Fading outlines trailing a dragged window.",
  ),
  setting(
    "effects.drop_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.drop_particles),
    never,
    "A burst where a dropped window lands.",
  ),
  setting(
    "effects.close_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.close_particles),
    never,
    "A burst off a window closed in the overview.",
  ),
  setting(
    "effects.open_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.open_particles),
    never,
    "A burst off the shown workspace as it opens.",
  ),
  setting(
    "effects.exit_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.exit_particles),
    never,
    "A burst off the windows zoomed into as it closes.",
  ),
];

fn needs_v2_rows(overview: &OverviewConfig) -> Option<&'static str> {
  (!overview.v2.layout.has_rows())
    .then_some("Only with layout: grid or curve.")
}

fn classic_only(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.engine == OverviewEngine::V2)
    .then_some("Only with the classic overview.")
}

fn needs_classic_highlight(
  overview: &OverviewConfig,
) -> Option<&'static str> {
  classic_only(overview).or_else(|| needs_highlight(overview))
}

fn needs_highlight(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.look.window_highlight.style
    == OverviewWindowHighlightStyle::None)
    .then_some("Only with a ring or a glow.")
}

fn needs_framed(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.wallpaper.style != OverviewWallpaperStyle::Framed)
    .then_some("Only with wallpaper.style: framed.")
}

fn needs_blurred(overview: &OverviewConfig) -> Option<&'static str> {
  (overview.wallpaper.style != OverviewWallpaperStyle::Blurred)
    .then_some("Only with wallpaper.style: blurred.")
}
