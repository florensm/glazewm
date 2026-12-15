//! Every setting the overview's settings panel changes: where it is in
//! the config, what it does, when it does anything, and the values it
//! steps through.
//!
//! Values pass through as JSON, which YAML reads as it is: each is read
//! and written through its field's own serde, so the panel can't put in
//! a value the config wouldn't load.

use serde_json::Value;
use wm_common::OverviewConfig;
use wm_platform::{
  Color, OverviewExposeArrange, OverviewLayout, OverviewWallpaperStyle,
  OverviewWindowHighlightStyle, OverviewWindows, OverviewWorkspaces,
};

/// Reads a setting's value out of what has it.
pub(super) type Get<T> = fn(&T) -> Value;

/// Writes a setting's value into what has it.
pub(super) type Set<T> = fn(&mut T, Value) -> anyhow::Result<()>;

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

  /// Whether it does anything with `T` as it is, e.g. `zoom` only for
  /// the workspaces in a list. The panel lists only those that do.
  pub applies: fn(&T) -> bool,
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
}

impl Group {
  pub const GENERAL: [Self; 5] = [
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
  None,
}

impl Unit {
  pub fn suffix(self) -> &'static str {
    match self {
      Self::Pixels => " px",
      Self::Milliseconds => " ms",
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
  applies: fn(&T) -> bool,
  help: &'static str,
) -> Setting<T> {
  Setting {
    key,
    help,
    group,
    kind,
    get: access.0,
    set: access.1,
    applies,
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

fn always<T>(_: &T) -> bool {
  true
}

/// `#rrggbbaa`, as the config writes colors.
pub(super) fn hex(color: Color) -> String {
  format!(
    "#{:02x}{:02x}{:02x}{:02x}",
    color.r, color.g, color.b, color.a
  )
}

fn on_edge(layout: &OverviewLayout) -> bool {
  !layout.workspaces.is_list()
    && layout.workspaces != OverviewWorkspaces::Hidden
}

fn in_list(layout: &OverviewLayout) -> bool {
  layout.workspaces.is_list()
}

fn spreads(layout: &OverviewLayout) -> bool {
  layout.windows == OverviewWindows::Spread && !layout.workspaces.is_list()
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
    ]),
    field!(workspaces),
    always,
    "Where the workspaces go: previews along an edge, hidden, or a \
     vertical or horizontal list of them all at one size. Lists need \
     windows: normal.",
  ),
  setting(
    "windows",
    Group::Layout,
    choice(&["\"spread\"", "\"normal\""]),
    field!(windows),
    always,
    "spread: side by side at one scale, every tab and minimized window \
     included. normal: as laid out on screen.",
  ),
  setting(
    "margin",
    Group::Layout,
    number(8.0, 120.0, 4.0, Unit::Pixels),
    field!(margin),
    always,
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
    always,
    "This layout's own open and close; inherit takes animation.style. \
     cascade is for lists. Close and reopen to see it.",
  ),
  setting(
    "workspace_size",
    Group::Layout,
    choice(&["\"small\"", "\"large\""]),
    field!(workspace_size),
    on_edge,
    "Size of the previews along the edge: a slim strip, or large.",
  ),
  setting(
    "scrolling_strip",
    Group::Layout,
    choice(&["\"visible\"", "\"whole\""]),
    field!(scrolling_strip),
    |layout| {
      !layout.workspaces.is_list()
        && layout.windows == OverviewWindows::Normal
    },
    "How much of a scrolling workspace shows large: the columns on \
     screen, or the whole strip scaled to fit.",
  ),
  setting(
    "zoom",
    Group::Layout,
    number(0.2, 0.9, 0.05, Unit::None),
    field!(zoom),
    in_list,
    "How large the selected workspace shows, as a part of the screen's \
     width.",
  ),
  setting(
    "workspace_gap",
    Group::Layout,
    number(0.0, 200.0, 4.0, Unit::Pixels),
    field!(workspace_gap),
    in_list,
    "Space between the workspaces in the list.",
  ),
  setting(
    "workspace_names",
    Group::Layout,
    choice(&["\"beside\"", "\"above\"", "\"below\"", "\"hidden\""]),
    field!(workspace_names),
    in_list,
    "Where each workspace's name goes.",
  ),
  setting(
    "unselected_opacity",
    Group::Layout,
    number(0.2, 1.0, 0.05, Unit::None),
    field!(unselected_opacity),
    in_list,
    "Opacity of the workspaces but the selected one.",
  ),
  setting(
    "unselected_scale",
    Group::Layout,
    number(0.7, 1.0, 0.02, Unit::None),
    field!(unselected_scale),
    in_list,
    "Size of the workspaces but the selected one, against it.",
  ),
  setting(
    "arrange",
    Group::Layout,
    choice(&["\"cluster\"", "\"grid\"", "\"rows\""]),
    field!(arrange),
    spreads,
    "cluster: one group, each window about where it sits. grid: even \
     cells in reading order. rows: as GNOME's overview has them.",
  ),
  setting(
    "window_gap",
    Group::Layout,
    number(0.0, 96.0, 4.0, Unit::Pixels),
    field!(window_gap),
    spreads,
    "Least space between the windows.",
  ),
  setting(
    "max_size",
    Group::Layout,
    number(0.6, 1.0, 0.02, Unit::None),
    field!(max_size),
    spreads,
    "Most of the room's width and height the windows take together.",
  ),
  setting(
    "grow_small_windows",
    Group::Layout,
    number(0.0, 0.6, 0.05, Unit::None),
    field!(grow_small_windows),
    |layout| {
      spreads(layout) && layout.arrange == OverviewExposeArrange::Cluster
    },
    "How much the cluster grows small windows against large ones.",
  ),
  setting(
    "rows_below",
    Group::Layout,
    number(0.0, 0.7, 0.05, Unit::None),
    field!(rows_below),
    |layout| {
      spreads(layout) && layout.arrange != OverviewExposeArrange::Rows
    },
    "Window scale under which a crowded workspace switches to rows; 0 \
     never does.",
  ),
  setting(
    "window_titles",
    Group::Layout,
    choice(&["\"hover\"", "\"always\""]),
    field!(window_titles),
    spreads,
    "Title of the picked window only, or of every window.",
  ),
  setting(
    "app_icons",
    Group::Layout,
    Kind::Toggle,
    field!(app_icons),
    spreads,
    "Each window's app icon, large in its middle.",
  ),
  setting(
    "minimized_windows",
    Group::Layout,
    choice(&["\"inline\"", "\"shelf\""]),
    field!(minimized_windows),
    spreads,
    "Minimized windows with the others, or in a row of small previews \
     along the bottom.",
  ),
  setting(
    "search_style",
    Group::Layout,
    choice(&["\"spread\"", "\"dim\"", "\"shelf\""]),
    field!(search_style),
    spreads,
    "How a search shows: the matches spread out alone, the rest dimmed, \
     or the rest on a shelf. Type a search before opening this panel.",
  ),
  setting(
    "search_scope",
    Group::Layout,
    choice(&["\"workspace\"", "\"all\""]),
    field!(search_scope),
    spreads,
    "Search the selected workspace's windows, or every workspace's on \
     the monitor.",
  ),
  setting(
    "letter_hints",
    Group::Layout,
    choice(&["\"off\"", "\"alt\""]),
    field!(letter_hints),
    spreads,
    "alt shows a letter on each window while Alt is held; Alt and the \
     letter picks it.",
  ),
  setting(
    "enlarge_key",
    Group::Layout,
    choice(&["\"none\"", "\"ctrl\""]),
    field!(enlarge_key),
    spreads,
    "ctrl enlarges the picked window while Ctrl is held.",
  ),
  setting(
    "pick_on_release",
    Group::Layout,
    Kind::Toggle,
    field!(pick_on_release),
    spreads,
    "Letting go of the modifier of the keybinding that opened the \
     overview picks the selected window, as Alt+Tab does.",
  ),
];

/// Settings of the whole overview, as `overview` has them.
pub(super) static GENERAL: &[Setting<OverviewConfig>] = &[
  setting(
    "layout",
    Group::Overview,
    Kind::LayoutName,
    field!(layout),
    always,
    "The layout toggle-overview opens on.",
  ),
  setting(
    "search_hint",
    Group::Overview,
    Kind::Toggle,
    field!(search_hint),
    always,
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
    always,
    "A monitor corner that opens the overview when the cursor rests in \
     it.",
  ),
  setting(
    "hot_corner.delay_ms",
    Group::Overview,
    number(0.0, 2000.0, 50.0, Unit::Milliseconds),
    field!(hot_corner.delay_ms),
    |overview| overview.hot_corner.corner != wm_common::HotCorner::None,
    "How long the cursor rests in the corner first.",
  ),
  setting(
    "look.corner_radius",
    Group::Look,
    number(0.0, 40.0, 1.0, Unit::Pixels),
    field!(look.corner_radius),
    always,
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
    always,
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
    always,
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
    always,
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
    always,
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
    always,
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
    always,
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
    always,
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
    always,
    "What matched, in the search results.",
  ),
  setting(
    "look.window_highlight.style",
    Group::Look,
    choice(&["\"ring\"", "\"glow\"", "\"none\""]),
    field!(look.window_highlight.style),
    always,
    "What marks the picked window: a ring, a glow fading out from its \
     edge, or only its title.",
  ),
  setting(
    "look.window_highlight.width",
    Group::Look,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(look.window_highlight.width),
    |overview| {
      overview.look.window_highlight.style
        != OverviewWindowHighlightStyle::None
    },
    "The ring's thickness, or the glow's reach.",
  ),
  setting(
    "look.window_highlight.gap",
    Group::Look,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(look.window_highlight.gap),
    |overview| {
      overview.look.window_highlight.style
        != OverviewWindowHighlightStyle::None
    },
    "Space between the window and its ring or glow.",
  ),
  setting(
    "wallpaper.style",
    Group::Wallpaper,
    choice(&["\"framed\"", "\"blurred\""]),
    field!(wallpaper.style),
    always,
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
    is_framed,
    "Around the framed panel.",
  ),
  setting(
    "wallpaper.padding",
    Group::Wallpaper,
    number(0.0, 64.0, 2.0, Unit::Pixels),
    field!(wallpaper.padding),
    is_framed,
    "Wallpaper showing around the windows on the panel.",
  ),
  setting(
    "wallpaper.shadow",
    Group::Wallpaper,
    Kind::Toggle,
    field!(wallpaper.shadow),
    is_framed,
    "Whether the panel casts a shadow.",
  ),
  setting(
    "wallpaper.blur",
    Group::Wallpaper,
    number(0.0, 120.0, 5.0, Unit::None),
    field!(wallpaper.blur),
    |overview| !is_framed(overview),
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
    |overview| !is_framed(overview),
    "A color over the blur; its alpha sets how dark.",
  ),
  setting(
    "animation.style",
    Group::Animation,
    choice(&["\"zoom\"", "\"fade\"", "\"none\""]),
    field!(animation.style),
    always,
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
    always,
    "Pace of the open alone; unset opens at easing's.",
  ),
  setting(
    "animation.easing",
    Group::Animation,
    choice(EASINGS),
    field!(animation.easing),
    always,
    "Pace of the open and close. A spring ignores the durations below.",
  ),
  setting(
    "animation.open_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.open_ms),
    always,
    "Length of the open, for a curve; 0 is instant.",
  ),
  setting(
    "animation.close_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.close_ms),
    always,
    "Length of the close, for a curve; 0 is instant.",
  ),
  setting(
    "animation.chrome_from",
    Group::Animation,
    number(0.0, 0.95, 0.05, Unit::None),
    field!(animation.chrome_from),
    always,
    "How far open the zoom is when names and highlights start to fade \
     in.",
  ),
  setting(
    "animation.switch",
    Group::Animation,
    choice(&["\"slide\"", "\"fade\"", "\"miniature\""]),
    field!(animation.switch),
    always,
    "How the workspace shown large changes, with the workspaces on an \
     edge: sliding in, fading, or flying out of its preview.",
  ),
  setting(
    "animation.switch_ms",
    Group::Animation,
    number(0.0, 1000.0, 20.0, Unit::Milliseconds),
    field!(animation.switch_ms),
    always,
    "About how long cards and windows take to move to a new selection \
     or layout.",
  ),
  setting(
    "animation.highlight_ms",
    Group::Animation,
    number(0.0, 600.0, 20.0, Unit::Milliseconds),
    field!(animation.highlight_ms),
    always,
    "How long highlights take to settle on what they mark next.",
  ),
  setting(
    "animation.bounce",
    Group::Animation,
    number(0.0, 0.8, 0.05, Unit::None),
    field!(animation.bounce),
    always,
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
    always,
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
    always,
    "Length of what a search moves; unset takes switch_ms.",
  ),
  setting(
    "effects.window_lift",
    Group::Effects,
    number(0.0, 0.15, 0.01, Unit::None),
    field!(effects.window_lift),
    always,
    "How much the picked window grows.",
  ),
  setting(
    "effects.dim",
    Group::Effects,
    number(0.0, 1.0, 0.04, Unit::None),
    field!(effects.dim),
    always,
    "How much other cards dim while one is hovered.",
  ),
  setting(
    "effects.stagger_ms",
    Group::Effects,
    number(0.0, 200.0, 5.0, Unit::Milliseconds),
    field!(effects.stagger_ms),
    always,
    "Delay between cards popping in as it opens; 0 brings them in as \
     one.",
  ),
  setting(
    "effects.glow",
    Group::Effects,
    Kind::Toggle,
    field!(effects.glow),
    always,
    "Accent glow around the selected workspace.",
  ),
  setting(
    "effects.pulse",
    Group::Effects,
    Kind::Toggle,
    field!(effects.pulse),
    |overview| overview.effects.glow,
    "The glow slowly breathes; keeps the overview drawing every frame.",
  ),
  setting(
    "effects.ripples",
    Group::Effects,
    Kind::Toggle,
    field!(effects.ripples),
    always,
    "Rings out of a clicked card or one a window lands on.",
  ),
  setting(
    "effects.jelly",
    Group::Effects,
    Kind::Toggle,
    field!(effects.jelly),
    always,
    "A card wobbles as a window lands on it.",
  ),
  setting(
    "effects.lean",
    Group::Effects,
    number(0.0, 24.0, 1.0, Unit::Pixels),
    field!(effects.lean),
    always,
    "How far a hovered card leans toward the cursor.",
  ),
  setting(
    "effects.squash",
    Group::Effects,
    number(0.0, 1.0, 0.1, Unit::None),
    field!(effects.squash),
    always,
    "How much a dragged window stretches with its speed.",
  ),
  setting(
    "effects.trail",
    Group::Effects,
    number(0.0, 8.0, 1.0, Unit::None),
    field!(effects.trail),
    always,
    "Fading outlines trailing a dragged window.",
  ),
  setting(
    "effects.drop_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.drop_particles),
    always,
    "A burst where a dropped window lands.",
  ),
  setting(
    "effects.close_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.close_particles),
    always,
    "A burst off a window closed in the overview.",
  ),
  setting(
    "effects.open_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.open_particles),
    always,
    "A burst off the shown workspace as it opens.",
  ),
  setting(
    "effects.exit_particles",
    Group::Effects,
    choice(PARTICLES),
    field!(effects.exit_particles),
    always,
    "A burst off the windows zoomed into as it closes.",
  ),
];

fn is_framed(overview: &OverviewConfig) -> bool {
  overview.wallpaper.style == OverviewWallpaperStyle::Framed
}
