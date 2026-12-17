//! The overview's pictures: each workspace card, its highlights, labels
//! and tags, the search field and the window being dragged. They are drawn
//! into bitmaps once and composited as thumbnails, scaled to wherever
//! they are on each frame.
//!
//! A card is drawn over its windows' previews: where a preview goes the
//! card is cut out, and titles and borders sit on top of the preview's
//! edges. GDI can't draw onto translucent pixels, so text and icons are
//! drawn opaquely into scratch bitmaps first and blended in.

use windows::Win32::Foundation::HWND;

use crate::{
  overview::{
    layout::{CardLook, CardMetrics, Placement, RectF, LABEL_HEIGHT},
    settings::{value_parts, ListLine, SettingsFocus, SettingsLayout},
    state::{SearchField, ShortcutGroup},
  },
  surface::Surface,
  text::{draw_text, is_installed, text_width, Align, Font, Fonts},
  window_icons::draw_window_icon,
  Color, CornerRadii, OverviewStyle, Rect,
};

/// Height and font size of the title strip under a window on a card.
const TILE_CAPTION: (f32, f32) = (16.0, 9.0);

/// Largest and smallest app icon shown over a window's preview on a card,
/// in logical pixels, and most of the window's shorter side it takes.
const TILE_ICON: (f32, f32, f32) = (28.0, 10.0, 0.3);

/// Height and font size of the title strip of the dragged window.
const GHOST_CAPTION: (f32, f32) = (18.0, 9.0);

/// Size of the dragged window's picture, in logical pixels.
pub(crate) const GHOST_SIZE: (f32, f32) = (200.0, 124.0);

/// Everything a card's picture depends on, so it is only redrawn when
/// something in it changes. Selection and hover aren't: they show as
/// highlights over it, so moving them redraws nothing.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct CardPicture {
  pub label: String,
  pub look: CardLook,

  /// Whether its workspace is displayed on its monitor.
  pub is_displayed: bool,

  /// Whether it is the "+" card of a workspace yet to be activated.
  pub is_new: bool,

  /// Whether it is the special workspace's card, tinted with the accent.
  pub is_special: bool,

  /// Whether a window is carried or dragged, which the special
  /// workspace's card invites to be dropped on.
  pub is_receiving: bool,

  /// Handles of minimized windows, shown as icons in the header.
  pub minimized: Vec<isize>,

  /// Where a scrolling workspace's monitor is on its strip, when the card
  /// shows more than that.
  pub viewport: Option<RectF>,

  pub tiles: Vec<TilePicture>,

  /// Where its stacks' tab bars show, cut out like the previews, with the
  /// bars' corners.
  pub tab_bars: Vec<(RectF, CornerRadii)>,

  /// Bumped as window icons arrive, so cards showing them redraw.
  pub icons: u64,
}

impl CardPicture {
  /// This picture for a card drawn `factor` times its size.
  fn scaled(&self, factor: f32) -> Self {
    let mut picture = self.clone();
    picture.viewport =
      self.viewport.map(|viewport| viewport.scaled(factor));

    for tile in &mut picture.tiles {
      tile.rect = tile.rect.scaled(factor);
      tile.hole = tile.hole.scaled(factor);
      tile.outline = tile.outline.scaled(factor);
    }

    let scale = |radius: i32| round(to_f32(radius) * factor);
    for (rect, radii) in &mut picture.tab_bars {
      *rect = rect.scaled(factor);
      *radii = CornerRadii {
        top_left: scale(radii.top_left),
        top_right: scale(radii.top_right),
        bottom_right: scale(radii.bottom_right),
        bottom_left: scale(radii.bottom_left),
      };
    }

    picture
  }
}

/// A window on a card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TilePicture {
  pub hwnd: isize,

  /// Where its preview shows.
  pub rect: RectF,

  /// Where the card is cut out for its preview: `rect`, grown to take in
  /// the window's own border and backdrop around it.
  pub hole: RectF,

  /// What its border goes around: `rect`, plus its stack's tab bar.
  pub outline: RectF,

  /// Title on a strip along its bottom; `None` for a stack's window,
  /// whose tab bar shows it.
  pub title: Option<String>,

  /// Whether its live preview shows; the card is cut out for it.
  pub has_preview: bool,

  pub opacity: f32,
  pub border_width: f32,
  pub border: Color,
}

/// How far a card's shadow fades out, and how far below the card it is
/// cast, in logical pixels.
const SHADOW: (f32, f32) = (22.0, 5.0);

/// Most pixels a card's picture is drawn with, 32 MiB of them. A card
/// bigger still, e.g. a long strip on a 4K monitor, is drawn smaller and
/// scaled up by DWM, so it can't take hundreds of MB or long to redraw.
const MAX_PICTURE_PIXELS: f32 = 8_388_608.0;

/// Corner radius of a card at scale 1, in pixels, rounded by `radius`
/// logical pixels (see `OverviewStyle::corner_radius`).
pub(crate) fn card_radius(metrics: &CardMetrics, radius: f32) -> f32 {
  radius * metrics.scale_factor * metrics.chrome
}

/// Pixel size of a card at scale 1.
#[allow(clippy::cast_possible_truncation)]
fn card_size(metrics: &CardMetrics) -> (i32, i32) {
  (metrics.width.ceil() as i32, metrics.height.ceil() as i32)
}

/// Room around a card in its picture for its shadow, in the picture's
/// pixels.
fn shadow_margin(metrics: &CardMetrics) -> i32 {
  round((SHADOW.0 + SHADOW.1) * metrics.scale_factor * metrics.chrome)
}

/// Pixel size of a picture of a card drawn at `metrics`, with room for its
/// shadow around it.
fn padded_size(metrics: &CardMetrics) -> (i32, i32) {
  let (width, height) = card_size(metrics);
  let margin = shadow_margin(metrics);
  (width + 2 * margin, height + 2 * margin)
}

/// The metrics a card's picture is drawn at, and how many times its size
/// that is: 1 unless that would take more than `MAX_PICTURE_PIXELS`.
fn drawn_metrics(metrics: &CardMetrics) -> (CardMetrics, f32) {
  let (width, height) = padded_size(metrics);
  let factor = (MAX_PICTURE_PIXELS / (to_f32(width) * to_f32(height)))
    .sqrt()
    .min(1.0);

  (metrics.scaled(factor), factor)
}

/// Pixel size of a card's picture: the card at scale 1, with room for its
/// shadow around it.
///
/// Always that size however big the card is shown: DWM scales it, so
/// moving the selection never redraws a card. A picture redrawn at a new
/// size flickers, since the new bitmap and its thumbnail's source rect
/// can't be swapped in at once.
pub(crate) fn picture_size(metrics: &CardMetrics) -> (i32, i32) {
  padded_size(&drawn_metrics(metrics).0)
}

/// Part of its full size a plain card's picture is drawn at: a flat color
/// scaled up by DWM looks the same, for a fraction of the memory.
const PLAIN_CARD_SCALE: f32 = 0.25;

/// The metrics a plain card's picture is drawn at.
fn plain_metrics(metrics: &CardMetrics) -> CardMetrics {
  drawn_metrics(metrics).0.scaled(PLAIN_CARD_SCALE)
}

/// Pixel size of a plain card's picture, which shows where its full
/// picture would.
pub(crate) fn plain_picture_size(metrics: &CardMetrics) -> (i32, i32) {
  padded_size(&plain_metrics(metrics))
}

/// Draws a card as a plain rounded rect of the card color, without its
/// shadow or contents, into `surface`, which must be `plain_picture_size`
/// big: quick to draw, it shows while the card itself waits to be drawn.
pub(crate) fn draw_plain_card(
  surface: &mut Surface,
  metrics: &CardMetrics,
  style: &OverviewStyle,
) {
  let metrics = plain_metrics(metrics);
  let (width, height) = card_size(&metrics);
  let margin = shadow_margin(&metrics);
  let units = Units {
    scale_factor: metrics.scale_factor * metrics.chrome,
  };

  surface.pixels().fill(0);
  surface.canvas().fill_rounded_rect(
    &Rect::from_xy(margin, margin, width, height),
    round(units.px(style.corner_radius)),
    style.card,
  );
}

/// Where a card's picture goes, shadow and all, for the card to show
/// where `placement` puts it.
pub(crate) fn picture_rect(
  metrics: &CardMetrics,
  placement: &Placement,
) -> RectF {
  let (drawn, factor) = drawn_metrics(metrics);
  let (width, height) = padded_size(&drawn);

  // Overview pixels per pixel of the picture.
  let scale = placement.scale / factor;
  let margin = to_f32(shadow_margin(&drawn)) * scale;
  let card = placement.rect(metrics);

  RectF::new(
    card.x - margin,
    card.y - margin,
    to_f32(width) * scale,
    to_f32(height) * scale,
  )
}

/// `color` with its alpha set to `alpha` (0 to 1).
pub(crate) fn with_alpha(color: Color, alpha: f32) -> Color {
  #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
  let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
  Color { a: alpha, ..color }
}

/// `color` with its alpha multiplied by `opacity`.
pub(crate) fn fade(color: Color, opacity: f32) -> Color {
  with_alpha(color, f32::from(color.a) / 255.0 * opacity)
}

/// Converts logical lengths into the pixels of a card's picture.
#[derive(Clone, Copy)]
struct Units {
  scale_factor: f32,
}

impl Units {
  /// `length` logical pixels.
  fn px(self, length: f32) -> f32 {
    length * self.scale_factor
  }
}

/// Draws a card with its shadow into `surface`, which must be
/// `picture_size` big.
///
/// `notify` is told when a window icon that wasn't cached yet arrives.
pub(crate) fn draw_card(
  surface: &mut Surface,
  picture: &CardPicture,
  metrics: &CardMetrics,
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  let (metrics, factor) = drawn_metrics(metrics);
  let picture = picture.scaled(factor);

  let (width, height) = card_size(&metrics);
  let Some(mut face) = Surface::new(width, height) else {
    return;
  };
  draw_face(&mut face, &picture, &metrics, style, notify);

  let units = Units {
    scale_factor: metrics.scale_factor * metrics.chrome,
  };
  let margin = shadow_margin(&metrics);
  let radius = round(units.px(style.corner_radius));
  let (blur, drop) = SHADOW;

  surface.pixels().fill(0);
  let mut canvas = surface.canvas();
  // Not under the card: its holes show what is under it, not its shadow.
  canvas.fill_shadow_around(
    &Rect::from_xy(margin, margin + round(units.px(drop)), width, height),
    &Rect::from_xy(margin, margin, width, height),
    radius,
    units.px(blur),
    Color {
      r: 0,
      g: 0,
      b: 0,
      a: 80,
    },
  );
  canvas.draw_premultiplied(margin, margin, face.pixels(), width, 1.0);
}

/// Draws a card itself into `surface`, which must be `card_size` big.
fn draw_face(
  surface: &mut Surface,
  picture: &CardPicture,
  metrics: &CardMetrics,
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  let units = Units {
    scale_factor: metrics.scale_factor * metrics.chrome,
  };

  surface.pixels().fill(0);
  let card = Rect::from_xy(0, 0, surface.width, surface.height);
  let radius = round(units.px(style.corner_radius));

  let is_inviting = picture.is_special && picture.is_receiving;

  let (fill, border, border_width) = if is_inviting {
    (
      with_alpha(style.accent, 0.15),
      with_alpha(style.accent, 0.85),
      2.5,
    )
  } else if picture.is_displayed {
    // Tinted, not outlined: the selection ring around it, usually on it,
    // would show as a second outline.
    (
      with_alpha(style.accent, 0.12),
      with_alpha(style.accent, 0.2),
      1.0,
    )
  } else if picture.is_special {
    (
      with_alpha(style.accent, 0.08),
      with_alpha(style.accent, 0.5),
      1.5,
    )
  } else if picture.is_new {
    (fade(style.card, 0.5), with_alpha(style.accent, 0.2), 1.0)
  } else {
    (style.card, with_alpha(style.accent, 0.2), 1.0)
  };

  {
    let mut canvas = surface.canvas();
    canvas.fill_rounded_rect(&card, radius, fill);
    canvas.stroke_rounded_rect(
      &card,
      radius,
      round(units.px(border_width)),
      border,
    );
  }

  if let Some(viewport) = &picture.viewport {
    draw_viewport(surface, viewport, units, style);
  }

  let mut fonts = Fonts::new(&style.font_family);
  if picture.look == CardLook::Classic {
    draw_header(surface, &mut fonts, picture, units, style, notify);
  }

  if picture.is_new {
    let color = with_alpha(style.subtext, 0.5);
    draw_plus(surface, &metrics.tile_area().to_rect(), units, color);
  }

  if picture.is_special && picture.tiles.is_empty() {
    let color = if is_inviting {
      style.accent
    } else {
      with_alpha(style.subtext, 0.6)
    };
    draw_text(
      surface,
      &fonts.get(units.px(12.0), false),
      "Drop windows here",
      &metrics.tile_area().to_rect(),
      color,
      Align::Center,
    );
  }

  {
    let mut canvas = surface.canvas();
    for (rect, radii) in &picture.tab_bars {
      canvas.erase_rect_with_corners(&rect.to_rect(), *radii);
    }
  }

  // Previews are cut out in stacking order, so a floating window's hole
  // clears what was drawn for the tiled window under it.
  let tile_radius = match picture.look {
    CardLook::Classic => 4.0_f32,
    CardLook::Clean => 6.0,
  }
  .min(style.corner_radius);
  for tile in &picture.tiles {
    draw_tile(
      surface,
      &mut fonts,
      tile,
      (units, tile_radius),
      style,
      notify,
    );
  }
}

/// Marks out where a scrolling workspace's monitor is on its strip: a
/// lighter frame around it, showing between its windows.
fn draw_viewport(
  surface: &mut Surface,
  viewport: &RectF,
  units: Units,
  style: &OverviewStyle,
) {
  let frame = viewport.inset(-units.px(5.0)).to_rect();
  let radius = round(units.px(9.0));

  let mut canvas = surface.canvas();
  canvas.fill_rounded_rect(&frame, radius, with_alpha(style.text, 0.05));
  canvas.stroke_rounded_rect(
    &frame,
    radius,
    round(units.px(1.5)).max(1),
    with_alpha(style.subtext, 0.32),
  );
}

/// Draws a "+" in the middle of `area`.
fn draw_plus(
  surface: &mut Surface,
  area: &Rect,
  units: Units,
  color: Color,
) {
  let length = round(
    units
      .px(44.0)
      .min(to_f32(area.height()) * 0.4)
      .min(to_f32(area.width()) * 0.4),
  );
  let thickness = round(units.px(4.0)).max(1);
  let (center_x, center_y) = (
    i32::midpoint(area.left, area.right),
    i32::midpoint(area.top, area.bottom),
  );

  let mut canvas = surface.canvas();
  for (width, height) in [(length, thickness), (thickness, length)] {
    canvas.fill_rounded_rect(
      &Rect::from_xy(
        center_x - width / 2,
        center_y - height / 2,
        width,
        height,
      ),
      thickness / 2,
      color,
    );
  }
}

/// Draws a card's name on the left, and its minimized windows (nothing to
/// draw them with) as small icons on the right.
fn draw_header(
  surface: &mut Surface,
  fonts: &mut Fonts,
  picture: &CardPicture,
  units: Units,
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  let header = units.px(28.0);
  let half = to_f32(surface.width) / 2.0;

  // The special workspace's name follows a diamond in the accent color.
  let mut label_left = units.px(12.0);
  if picture.is_special {
    label_left += draw_diamond(
      surface,
      (label_left, header / 2.0),
      units,
      style.accent,
    );
  }

  draw_text(
    surface,
    &fonts.get(units.px(12.0), picture.is_displayed),
    &picture.label,
    &RectF::new(label_left, 0.0, half, header).to_rect(),
    if picture.is_displayed {
      style.accent
    } else {
      style.subtext
    },
    Align::Left,
  );

  let mut x = to_f32(surface.width) - units.px(10.0);
  for hwnd in &picture.minimized {
    x -= units.px(16.0);
    let icon =
      RectF::new(x, units.px(7.0), units.px(14.0), units.px(14.0));
    draw_window_icon(surface, *hwnd, &icon.to_rect(), 0.6, notify);
  }
}

/// Draws the special workspace's diamond with its left corner at `left`,
/// `center_y`. Returns how much room it takes, its gap after it included.
fn draw_diamond(
  surface: &mut Surface,
  (left, center_y): (f32, f32),
  units: Units,
  color: Color,
) -> f32 {
  let size = units.px(4.0);
  let center_x = left + size;
  let corners = [
    (center_x, center_y - size),
    (center_x + size, center_y),
    (center_x, center_y + size),
    (center_x - size, center_y),
  ];

  let mut canvas = surface.canvas();
  for (index, from) in corners.iter().enumerate() {
    let to = corners[(index + 1) % corners.len()];
    canvas.stroke_line(*from, to, units.px(1.5), color);
  }

  size * 2.0 + units.px(6.0)
}

/// Draws a window on a card: a hole for its preview with its app's icon
/// in the middle (or just the icon when it has none), its title along the
/// bottom, and a border around it and its stack's tab bar.
fn draw_tile(
  surface: &mut Surface,
  fonts: &mut Fonts,
  tile: &TilePicture,
  (units, radius): (Units, f32),
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  let rect = tile.rect.to_rect();
  let radius_px = units.px(radius);
  let radius = round(radius_px);
  let opacity = tile.opacity;

  if tile.has_preview {
    // Rounded concentrically with the preview's own corners.
    let grown = (tile.rect.x - tile.hole.x)
      .max(tile.rect.y - tile.hole.y)
      .max(tile.hole.right() - tile.rect.right())
      .max(tile.hole.bottom() - tile.rect.bottom());
    surface
      .canvas()
      .erase_rounded_rect(&tile.hole.to_rect(), round(radius_px + grown));

    // Over the preview, which the card is above: on a disc, so it reads
    // on any content.
    let (largest, smallest, share) = TILE_ICON;
    let size = units.px(largest).min(tile.rect.w.min(tile.rect.h) * share);
    if size >= units.px(smallest) {
      let (cx, cy) = tile.rect.center();
      let disc = size * 1.5;
      surface.canvas().fill_rounded_rect(
        &RectF::new(cx - disc / 2.0, cy - disc / 2.0, disc, disc)
          .to_rect(),
        round(disc / 2.0),
        fade(style.card, 0.8 * opacity),
      );
      let icon = RectF::new(cx - size / 2.0, cy - size / 2.0, size, size);
      draw_window_icon(
        surface,
        tile.hwnd,
        &icon.to_rect(),
        opacity,
        notify,
      );
    }
  } else {
    surface.canvas().fill_rounded_rect(
      &rect,
      radius,
      fade(style.surface, opacity),
    );

    let size = units
      .px(36.0)
      .min(to_f32(rect.height()) / 2.0)
      .min(to_f32(rect.width()) / 2.0);
    let icon = RectF::new(
      to_f32(rect.left + rect.right) / 2.0 - size / 2.0,
      to_f32(rect.top + rect.bottom) / 2.0 - size / 2.0,
      size,
      size,
    );
    draw_window_icon(
      surface,
      tile.hwnd,
      &icon.to_rect(),
      0.5 * opacity,
      notify,
    );
  }

  if let Some(title) = &tile.title {
    draw_caption(
      surface,
      fonts,
      title,
      &rect,
      (
        units.px(TILE_CAPTION.0),
        units.px(TILE_CAPTION.1),
        units.px(4.0),
      ),
      style,
      opacity,
    );
  }

  if tile.border_width > 0.0 {
    surface.canvas().stroke_rounded_rect(
      &tile.outline.to_rect(),
      radius,
      round(units.px(tile.border_width)).max(1),
      fade(tile.border, opacity),
    );
  }
}

/// Middle of a stretchable picture, wide enough that DWM's filtering at
/// its edges only ever mixes in more of it.
pub(crate) const SLICE_MIDDLE: i32 = 4;

/// A rounded ring drawn once, then stretched to any size by showing its
/// corners as they are and stretching the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SliceLook {
  /// Corner radius, in pixels.
  pub radius: i32,
  pub border: Color,
  pub border_width: i32,

  /// How far, in pixels, a soft glow of `border` reaches out of the
  /// rounded rect, which is left empty; `0` draws the ring instead.
  pub glow: i32,
}

impl SliceLook {
  /// A ring of `width` pixels in `color`, rounded by `radius`.
  pub fn ring(radius: i32, width: i32, color: Color) -> Self {
    Self {
      radius,
      border: color,
      border_width: width,
      glow: 0,
    }
  }

  /// A glow of `color` fading out over `reach` pixels around a rect
  /// rounded by `radius`.
  pub fn glow(radius: i32, reach: i32, color: Color) -> Self {
    Self {
      radius,
      border: color,
      border_width: 0,
      glow: reach.max(1),
    }
  }

  /// Pixels of each corner of its picture: room for the rounding, the
  /// border and the glow.
  pub fn corner(&self) -> i32 {
    self.radius.max(self.border_width).max(1) + 1 + self.glow
  }
}

/// Draws `look` into `surface`, `2 * corner + SLICE_MIDDLE` pixels square.
pub(crate) fn draw_slices(surface: &mut Surface, look: &SliceLook) {
  surface.pixels().fill(0);
  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let mut canvas = surface.canvas();

  if look.glow > 0 {
    let inner = Rect::from_xy(
      look.glow,
      look.glow,
      rect.width() - 2 * look.glow,
      rect.height() - 2 * look.glow,
    );
    #[allow(clippy::cast_precision_loss)]
    canvas.fill_shadow_around(
      &inner,
      &inner,
      look.radius,
      look.glow as f32,
      look.border,
    );
  } else if look.border.a > 0 && look.border_width > 0 {
    canvas.stroke_rounded_rect(
      &rect,
      look.radius,
      look.border_width,
      look.border,
    );
  }
}

/// Height, padding, icon size, gap after the icon and font size of the
/// tag under the picked window, in logical pixels.
const TAG: (f32, f32, f32, f32, f32) = (30.0, 12.0, 16.0, 8.0, 12.5);

/// What the tag under the picked window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TagPicture {
  pub hwnd: isize,
  pub text: String,

  /// Bumped as window icons arrive, so the tag picks up its window's.
  pub icons: u64,
}

/// Side of the app icon `expose.app_icons` shows in each window, with its
/// backing, in logical pixels.
pub(crate) const ICON_BADGE: f32 = 72.0;

/// Draws window `hwnd`'s app icon on a rounded backing into `surface`,
/// `ICON_BADGE` square.
pub(crate) fn draw_icon_badge(
  surface: &mut Surface,
  hwnd: isize,
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  surface.pixels().fill(0);
  let side = surface.width.min(surface.height);
  let rect = Rect::from_xy(0, 0, side, side);
  surface.canvas().fill_rounded_rect(
    &rect,
    side * 2 / 9,
    with_alpha(style.card, 0.82),
  );
  let inset = side / 6;
  let icon =
    Rect::from_xy(inset, inset, side - 2 * inset, side - 2 * inset);
  draw_window_icon(surface, hwnd, &icon, 1.0, notify);
}

/// Pixel size of `tag`, at most `max_width` wide.
pub(crate) fn tag_size(
  tag: &TagPicture,
  style: &OverviewStyle,
  scale_factor: f32,
  max_width: f32,
) -> (i32, i32) {
  let px = |length: f32| length * scale_factor;
  let (height, padding, icon, gap, font_size) = TAG;
  let mut fonts = Fonts::new(&style.font_family);
  let text =
    to_f32(text_width(&fonts.get(px(font_size), false), &tag.text));

  let width = (px(2.0 * padding + icon + gap) + text).min(max_width);
  (round(width).max(1), round(px(height)).max(1))
}

/// Draws `tag` into `surface`, `tag_size` big: its window's icon and
/// title on a pill.
pub(crate) fn draw_tag(
  surface: &mut Surface,
  tag: &TagPicture,
  style: &OverviewStyle,
  scale_factor: f32,
  notify: (HWND, u32),
) {
  let px = |length: f32| length * scale_factor;
  let (_, padding, icon, gap, font_size) = TAG;
  surface.pixels().fill(0);

  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let radius = surface.height / 2;
  surface.canvas().fill_rounded_rect(
    &rect,
    radius,
    with_alpha(style.card, 0.94),
  );

  let icon_rect = RectF::new(
    px(padding),
    (to_f32(surface.height) - px(icon)) / 2.0,
    px(icon),
    px(icon),
  );
  draw_window_icon(surface, tag.hwnd, &icon_rect.to_rect(), 1.0, notify);

  let mut fonts = Fonts::new(&style.font_family);
  draw_text(
    surface,
    &fonts.get(px(font_size), false),
    &tag.text,
    &Rect::from_ltrb(
      round(px(padding + icon + gap)),
      0,
      surface.width - round(px(padding)),
      surface.height,
    ),
    style.text,
    Align::Left,
  );
}

/// Padding and font size of a workspace's name shown beside its card,
/// in logical pixels.
const LABEL: (f32, f32) = (9.0, 11.5);

/// A workspace's name shown beside its card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LabelPicture {
  pub text: String,
  pub is_displayed: bool,
  pub is_special: bool,
}

/// Pixel size of `label`.
pub(crate) fn label_size(
  label: &LabelPicture,
  style: &OverviewStyle,
  scale_factor: f32,
) -> (i32, i32) {
  let units = Units { scale_factor };
  let (padding, font_size) = LABEL;
  let mut fonts = Fonts::new(&style.font_family);
  let text = text_width(
    &fonts.get(units.px(font_size), label.is_displayed),
    &label.text,
  );
  let diamond = if label.is_special {
    units.px(14.0)
  } else {
    0.0
  };

  (
    round(units.px(2.0 * padding) + diamond + to_f32(text)).max(1),
    round(units.px(LABEL_HEIGHT)).max(1),
  )
}

/// Draws `label` into `surface`, `label_size` big: the name on a pill,
/// in the accent color for the focused workspace.
pub(crate) fn draw_label(
  surface: &mut Surface,
  label: &LabelPicture,
  style: &OverviewStyle,
  scale_factor: f32,
) {
  let units = Units { scale_factor };
  let (padding, font_size) = LABEL;
  surface.pixels().fill(0);

  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let radius = surface.height / 2;
  surface.canvas().fill_rounded_rect(
    &rect,
    radius,
    with_alpha(style.card, 0.82),
  );

  let mut left = units.px(padding);
  if label.is_special {
    left += draw_diamond(
      surface,
      (left, to_f32(surface.height) / 2.0),
      units,
      style.accent,
    );
  }

  let mut fonts = Fonts::new(&style.font_family);
  draw_text(
    surface,
    &fonts.get(units.px(font_size), label.is_displayed),
    &label.text,
    &Rect::from_ltrb(round(left), 0, surface.width, surface.height),
    if label.is_displayed {
      style.accent
    } else {
      with_alpha(style.text, 0.9)
    },
    Align::Left,
  );
}

/// Font size and padding of the note shown where a workspace has no
/// windows, in logical pixels.
const NOTE_FONT: f32 = 15.0;
const NOTE_PADDING: f32 = 16.0;

/// Pixel size of the note `text`.
/// Diameter of the close button on the picked window, in logical pixels.
pub(crate) const CLOSE_BUTTON: f32 = 26.0;

/// What the close button on the picked window looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClosePicture {
  pub fill: Color,
  pub cross: Color,
}

impl ClosePicture {
  pub fn new(style: &OverviewStyle) -> Self {
    Self {
      fill: with_alpha(style.card, 0.95),
      cross: style.text,
    }
  }
}

/// Pixel size of the close button.
pub(crate) fn close_size(scale_factor: f32) -> (i32, i32) {
  let size = round(CLOSE_BUTTON * scale_factor).max(1);
  (size, size)
}

/// Draws the close button into `surface`, `close_size` big: an `×` on a
/// round chip.
pub(crate) fn draw_close(
  surface: &mut Surface,
  look: ClosePicture,
  scale_factor: f32,
) {
  surface.pixels().fill(0);
  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let radius = surface.width / 2;
  surface.canvas().fill_rounded_rect(&rect, radius, look.fill);

  let size = to_f32(surface.width);
  let (near, far) = (size * 0.36, size * 0.64);
  let thickness = 1.8 * scale_factor;
  let mut canvas = surface.canvas();
  canvas.stroke_line((near, near), (far, far), thickness, look.cross);
  canvas.stroke_line((far, near), (near, far), thickness, look.cross);
}

pub(crate) fn note_size(
  text: &str,
  style: &OverviewStyle,
  scale_factor: f32,
) -> (i32, i32) {
  let px = |length: f32| length * scale_factor;
  let mut fonts = Fonts::new(&style.font_family);
  let width = text_width(&fonts.get(px(NOTE_FONT), false), text);
  (
    width.max(1) + round(px(2.0 * NOTE_PADDING)),
    round(px(NOTE_FONT * 2.2)).max(1),
  )
}

/// Draws the note `text` into `surface`, `note_size` big: on a pill, to
/// read on any wallpaper.
pub(crate) fn draw_note(
  surface: &mut Surface,
  text: &str,
  style: &OverviewStyle,
  scale_factor: f32,
) {
  surface.pixels().fill(0);
  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let radius = surface.height / 2;
  surface.canvas().fill_rounded_rect(
    &rect,
    radius,
    with_alpha(style.card, 0.85),
  );

  let mut fonts = Fonts::new(&style.font_family);
  draw_text(
    surface,
    &fonts.get(NOTE_FONT * scale_factor, false),
    text,
    &rect,
    with_alpha(style.subtext, 0.8),
    Align::Center,
  );
}

/// Font size of a placeholder's title, in logical pixels.
const PLACEHOLDER_TITLE: f32 = 12.0;

/// Largest size a placeholder is drawn at, in logical pixels: what shows
/// in place of a window that renders nothing to a thumbnail, e.g. a
/// minimized one. It is drawn smaller where it shows smaller.
pub(crate) const PLACEHOLDER_SIZE: (f32, f32) = (1280.0, 800.0);

/// Draws a placeholder for window `hwnd` titled `title` over all of
/// `surface`: a glass window outline with its app's icon in the middle.
pub(crate) fn draw_placeholder(
  surface: &mut Surface,
  hwnd: isize,
  title: &str,
  scale_factor: f32,
  style: &OverviewStyle,
  notify: (HWND, u32),
) {
  let units = Units { scale_factor };
  let (width, height) = (to_f32(surface.width), to_f32(surface.height));
  let rect = RectF::new(0.0, 0.0, width, height).to_rect();

  // Gray, with the wallpaper showing through a little, as it isn't really
  // there; a faint title bar and a light edge make it read as a window.
  let radius = round(units.px(style.corner_radius));
  let bar = units.px(26.0).min(height / 4.0);
  surface.pixels().fill(0);
  {
    let mut canvas = surface.canvas();
    canvas.fill_rounded_rect(
      &rect,
      radius,
      with_alpha(style.surface, 0.75),
    );
    canvas.fill_rect_with_corners(
      &RectF::new(0.0, 0.0, width, bar).to_rect(),
      CornerRadii {
        top_left: radius,
        top_right: radius,
        bottom_right: 0,
        bottom_left: 0,
      },
      with_alpha(style.text, 0.05),
    );
    canvas.stroke_rounded_rect(
      &rect,
      radius,
      round(units.px(1.0)).max(1),
      with_alpha(style.text, 0.18),
    );
  }

  // The icon, and the title centered under it, together in the middle.
  let font_size = units.px(PLACEHOLDER_TITLE);
  let title_height = (font_size * 1.6).round();
  let gap = units.px(8.0);
  let size = units
    .px(48.0)
    .min((height - title_height - gap) * 0.6)
    .min(width / 2.0)
    .max(0.0);
  let top = (height - size - gap - title_height) / 2.0;
  let icon = RectF::new((width - size) / 2.0, top, size, size);
  draw_window_icon(surface, hwnd, &icon.to_rect(), 0.9, notify);

  let inset = units.px(10.0);
  draw_text(
    surface,
    &Fonts::new(&style.font_family).get(font_size, false),
    title,
    &RectF::new(
      inset,
      top + size + gap,
      (width - 2.0 * inset).max(0.0),
      title_height,
    )
    .to_rect(),
    style.text,
    Align::Center,
  );
}

/// Draws the picture of a dragged or carried window titled `title` into
/// `surface`. Its preview shows through the middle.
pub(crate) fn draw_ghost(
  surface: &mut Surface,
  title: &str,
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let px = |length: f32| length * scale_factor;
  surface.pixels().fill(0);

  let rect = Rect::from_xy(0, 0, surface.width, surface.height);
  let mut fonts = Fonts::new(&style.font_family);

  draw_caption(
    surface,
    &mut fonts,
    title,
    &rect,
    (px(GHOST_CAPTION.0), px(GHOST_CAPTION.1), px(4.0)),
    style,
    1.0,
  );

  surface.canvas().stroke_rounded_rect(
    &rect,
    round(px(8.0)),
    round(px(2.0)).max(1),
    style.accent,
  );
}

/// Width at least of the search field, its padding and the gap between
/// its parts, in logical pixels.
const SEARCH_FIELD: (f32, f32, f32) = (360.0, 14.0, 10.0);

/// The search icon of Windows' icon fonts, and those fonts, newest first.
const SEARCH_GLYPH: &str = "\u{e721}";
const ICON_FAMILIES: [&str; 2] =
  ["Segoe Fluent Icons", "Segoe MDL2 Assets"];

/// Height, side padding and corner radius of a key cap, in logical
/// pixels.
const KEY_CAP: (f32, f32, f32) = (22.0, 7.0, 6.0);

/// Where the search line's controls are, in its picture.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SearchControls {
  pub field: Rect,
  pub shortcuts: Rect,
}

/// Draws the search line, centered, into `surface`: the search field (a
/// search icon and what to do) and beside it the chip that opens the
/// keyboard shortcuts, ringed while they are open. During a search, which
/// the search box shows, only the chip.
pub(crate) fn draw_search(
  surface: &mut Surface,
  search: &SearchField,
  shows_shortcuts: bool,
  scale_factor: f32,
  style: &OverviewStyle,
) -> SearchControls {
  let px = |length: f32| round(length * scale_factor);
  let (min_width, padding, gap) = SEARCH_FIELD;
  surface.pixels().fill(0);

  let mut fonts = Fonts::new(&style.font_family);
  let font = fonts.get(13.0 * scale_factor, false);
  let key_font = fonts.get(11.0 * scale_factor, true);
  let icon = ICON_FAMILIES
    .into_iter()
    .find(|family| is_installed(family))
    .map(|family| Fonts::new(family).get(14.0 * scale_factor, false));

  let height = surface.height;
  let chip_width = shortcuts_chip_width(&font, &key_font, scale_factor);

  // During a search the search box shows it; only the chip stays here.
  if !search.query.is_empty() {
    let chip = Rect::from_xy(
      (surface.width - chip_width) / 2,
      0,
      chip_width.min(surface.width),
      height,
    );
    draw_search_pill(surface, &chip, shows_shortcuts, scale_factor, style);
    draw_shortcuts_chip(
      surface,
      &chip,
      [&font, &key_font],
      scale_factor,
      style,
    );
    return SearchControls {
      field: Rect::from_xy(0, 0, 0, 0),
      shortcuts: chip,
    };
  }

  let text = "Type to search";
  let icon_width = icon
    .as_ref()
    .map_or(0, |icon| text_width(icon, SEARCH_GLYPH));
  let field_width =
    (icon_width + text_width(&font, text) + 2 * px(gap) + 2 * px(padding))
      .max(px(min_width));
  let total = (field_width + px(gap) + chip_width).min(surface.width);
  let field = Rect::from_xy(
    (surface.width - total) / 2,
    0,
    total - px(gap) - chip_width,
    height,
  );
  let chip = Rect::from_xy(field.right + px(gap), 0, chip_width, height);

  draw_search_pill(surface, &field, false, scale_factor, style);
  draw_search_pill(surface, &chip, shows_shortcuts, scale_factor, style);

  let mut left = field.left + px(padding);
  if let Some(icon) = &icon {
    let rect = Rect::from_xy(left, 0, icon_width, height);
    let color = with_alpha(style.subtext, 0.8);
    draw_text(surface, icon, SEARCH_GLYPH, &rect, color, Align::Left);
    left += icon_width + px(gap);
  }
  draw_text(
    surface,
    &font,
    text,
    &Rect::from_ltrb(left, 0, field.right - px(padding), height),
    with_alpha(style.subtext, 0.7),
    Align::Left,
  );

  draw_shortcuts_chip(
    surface,
    &chip,
    [&font, &key_font],
    scale_factor,
    style,
  );

  SearchControls {
    field,
    shortcuts: chip,
  }
}

/// What the search field says of a search's matches: which one is picked
/// of how many, or how many there are while none is.
fn search_hits(search: &SearchField) -> String {
  match (search.query.is_empty(), search.hits, search.current) {
    (true, ..) => String::new(),
    (false, 0, _) => "No matches".to_string(),
    (false, hits, Some(current)) => format!("{} of {hits}", current + 1),
    (false, 1, None) => "1 match".to_string(),
    (false, hits, None) => format!("{hits} matches"),
  }
}

/// Label of the chip that opens the shortcut sheet, and the key that
/// does.
const SHORTCUTS_LABEL: &str = "Shortcuts";
const SHORTCUTS_KEY: &str = "F1";

/// Width of the chip that opens the shortcut sheet.
fn shortcuts_chip_width(
  font: &Font,
  key_font: &Font,
  scale_factor: f32,
) -> i32 {
  let (_, padding, gap) = SEARCH_FIELD;
  key_cap_width(key_font, SHORTCUTS_KEY, scale_factor)
    + text_width(font, SHORTCUTS_LABEL)
    + round((2.0 * padding + gap) * scale_factor)
}

/// Draws the key cap and label of the chip that opens the shortcut
/// sheet into `chip`, in the label's font and the key's.
fn draw_shortcuts_chip(
  surface: &mut Surface,
  chip: &Rect,
  [font, key_font]: [&Font; 2],
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let px = |length: f32| round(length * scale_factor);
  let (_, padding, gap) = SEARCH_FIELD;
  let height = chip.height();

  let cap_width = key_cap_width(key_font, SHORTCUTS_KEY, scale_factor);
  let cap =
    key_cap_rect(chip.left + px(padding), height, cap_width, scale_factor);
  let cap =
    Rect::from_xy(cap.left, chip.top + cap.top, cap_width, cap.height());
  draw_key_cap(
    surface,
    &cap,
    SHORTCUTS_KEY,
    key_font,
    scale_factor,
    style,
  );
  draw_text(
    surface,
    font,
    SHORTCUTS_LABEL,
    &Rect::from_ltrb(
      cap.right + px(gap),
      chip.top,
      chip.right - px(padding),
      chip.bottom,
    ),
    with_alpha(style.subtext, 0.9),
    Align::Left,
  );
}

/// Fills `rect` as a pill of the search line, ringed in the accent if
/// `is_ringed`.
fn draw_search_pill(
  surface: &mut Surface,
  rect: &Rect,
  is_ringed: bool,
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let radius = rect.height() / 2;
  let mut canvas = surface.canvas();
  canvas.fill_rounded_rect(rect, radius, with_alpha(style.card, 0.88));
  if is_ringed {
    canvas.stroke_rounded_rect(
      rect,
      radius,
      round(2.0 * scale_factor).max(1),
      with_alpha(style.accent, 0.9),
    );
  }
}

/// Width of a key cap showing `key` in `font`.
fn key_cap_width(font: &Font, key: &str, scale_factor: f32) -> i32 {
  let (height, padding, _) = KEY_CAP;
  (text_width(font, key) + round(2.0 * padding * scale_factor))
    .max(round(height * scale_factor))
}

/// A key cap `width` wide from `left`, centered on a line `line` tall.
fn key_cap_rect(
  left: i32,
  line: i32,
  width: i32,
  scale_factor: f32,
) -> Rect {
  let height = round(KEY_CAP.0 * scale_factor);
  Rect::from_xy(left, (line - height) / 2, width, height)
}

/// Draws `key` on a key cap filling `rect`.
fn draw_key_cap(
  surface: &mut Surface,
  rect: &Rect,
  key: &str,
  font: &Font,
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let radius = round(KEY_CAP.2 * scale_factor);
  {
    let mut canvas = surface.canvas();
    canvas.fill_rounded_rect(rect, radius, with_alpha(style.text, 0.1));
    canvas.stroke_rounded_rect(
      rect,
      radius,
      round(scale_factor).max(1),
      with_alpha(style.text, 0.16),
    );
  }
  draw_text(
    surface,
    font,
    key,
    rect,
    with_alpha(style.text, 0.9),
    Align::Center,
  );
}

/// Padding, title height and gap under it, column gap, group title
/// height, and row height of the shortcut sheet, in logical pixels.
const SHEET: (f32, f32, f32, f32, f32, f32) =
  (28.0, 22.0, 20.0, 36.0, 22.0, 32.0);

/// Gap between a shortcut's key cap and what it does, in logical pixels.
const SHEET_KEY_GAP: f32 = 10.0;

/// The fonts of the shortcut sheet: its title, group titles and keys, and
/// what the keys do.
fn sheet_fonts(style: &OverviewStyle, scale_factor: f32) -> [Font; 3] {
  let mut fonts = Fonts::new(&style.font_family);
  [
    fonts.get(15.0 * scale_factor, true),
    fonts.get(11.0 * scale_factor, true),
    fonts.get(12.5 * scale_factor, false),
  ]
}

/// Pixel size of the shortcut sheet listing `groups`, and each column's
/// width.
fn sheet_layout(
  groups: &[ShortcutGroup],
  scale_factor: f32,
  style: &OverviewStyle,
) -> ((i32, i32), Vec<i32>) {
  let px = |length: f32| round(length * scale_factor);
  let (padding, title, title_gap, column_gap, group_title, row) = SHEET;
  let [_, key_font, font] = sheet_fonts(style, scale_factor);

  let columns = groups
    .iter()
    .map(|group| {
      group
        .shortcuts
        .iter()
        .map(|shortcut| {
          key_cap_width(&key_font, &shortcut.key, scale_factor)
            + px(SHEET_KEY_GAP)
            + text_width(&font, &shortcut.action)
        })
        .chain([text_width(&key_font, &group.title.to_uppercase())])
        .max()
        .unwrap_or(0)
    })
    .collect::<Vec<_>>();

  let rows = groups
    .iter()
    .map(|group| group.shortcuts.len())
    .max()
    .unwrap_or(0);
  let gaps = i32::try_from(columns.len().saturating_sub(1)).unwrap_or(0);
  let size = (
    columns.iter().sum::<i32>() + gaps * px(column_gap) + 2 * px(padding),
    px(2.0 * padding + title + title_gap + group_title)
      + px(row) * i32::try_from(rows).unwrap_or(0),
  );
  (size, columns)
}

/// Pixel size of the shortcut sheet listing `groups`.
pub(crate) fn sheet_size(
  groups: &[ShortcutGroup],
  scale_factor: f32,
  style: &OverviewStyle,
) -> (i32, i32) {
  sheet_layout(groups, scale_factor, style).0
}

/// Draws the sheet of keyboard shortcuts listing `groups` into `surface`,
/// `sheet_size` big: a column per step, each key on a key cap.
pub(crate) fn draw_sheet(
  surface: &mut Surface,
  groups: &[ShortcutGroup],
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let px = |length: f32| round(length * scale_factor);
  let (padding, title, title_gap, column_gap, group_title, row) = SHEET;
  let (_, columns) = sheet_layout(groups, scale_factor, style);
  let [title_font, key_font, font] = sheet_fonts(style, scale_factor);
  surface.pixels().fill(0);

  let sheet = Rect::from_xy(0, 0, surface.width, surface.height);
  surface.canvas().fill_rounded_rect(
    &sheet,
    px(18.0),
    with_alpha(style.card, 0.96),
  );

  let top = px(padding);
  draw_text(
    surface,
    &title_font,
    "Keyboard shortcuts",
    &Rect::from_ltrb(
      px(padding),
      top,
      sheet.right - px(padding),
      top + px(title),
    ),
    style.text,
    Align::Left,
  );

  let groups_top = top + px(title + title_gap);
  let mut left = px(padding);
  for (group, width) in groups.iter().zip(columns) {
    draw_text(
      surface,
      &key_font,
      &group.title.to_uppercase(),
      &Rect::from_xy(left, groups_top, width, px(group_title)),
      with_alpha(style.subtext, 0.8),
      Align::Left,
    );

    let mut y = groups_top + px(group_title);
    for shortcut in &group.shortcuts {
      let cap_width =
        key_cap_width(&key_font, &shortcut.key, scale_factor);
      let cap = key_cap_rect(left, px(row), cap_width, scale_factor);
      let cap =
        Rect::from_xy(cap.left, y + cap.top, cap.width(), cap.height());
      draw_key_cap(
        surface,
        &cap,
        &shortcut.key,
        &key_font,
        scale_factor,
        style,
      );
      draw_text(
        surface,
        &font,
        &shortcut.action,
        &Rect::from_ltrb(
          cap.right + px(SHEET_KEY_GAP),
          y,
          left + width,
          y + px(row),
        ),
        style.text,
        Align::Left,
      );
      y += px(row);
    }
    left += width + px(column_gap);
  }
}

/// Color of a note in the settings panel saying something went wrong.
const SETTINGS_ERROR: Color = Color {
  r: 0xf3,
  g: 0x8b,
  b: 0xa8,
  a: 0xff,
};

/// What the settings panel's footer says without a note.
pub(crate) const SETTINGS_HINTS: &str =
  "\u{2190}\u{2192} change   \u{23ce} save   \u{232b} undo   Tab layout   Esc close";

/// The fonts of the settings panel: its title, group titles, rows, and
/// help and footer.
fn settings_fonts(style: &OverviewStyle, scale_factor: f32) -> [Font; 4] {
  let mut fonts = Fonts::new(&style.font_family);
  [
    fonts.get(15.0 * scale_factor, true),
    fonts.get(11.0 * scale_factor, true),
    fonts.get(12.5 * scale_factor, false),
    fonts.get(11.5 * scale_factor, false),
  ]
}

/// Draws the settings panel `focus` has into `surface`, laid out as
/// `layout`: each group's settings, the selected one's value between
/// arrows and its help under the list, and a note or `hints`, its keys,
/// along the bottom.
pub(crate) fn draw_settings(
  surface: &mut Surface,
  focus: &SettingsFocus,
  layout: &SettingsLayout,
  scale_factor: f32,
  style: &OverviewStyle,
  hints: &str,
) {
  let px = |length: f32| round(length * scale_factor);
  let settings = &focus.settings;
  let [title_font, group_font, font, small_font] =
    settings_fonts(style, scale_factor);
  surface.pixels().fill(0);

  let panel = Rect::from_xy(0, 0, surface.width, surface.height);
  {
    let mut canvas = surface.canvas();
    canvas.fill_rounded_rect(
      &panel,
      px(18.0),
      with_alpha(style.card, 0.96),
    );
    canvas.stroke_rounded_rect(
      &panel,
      px(18.0),
      px(1.0).max(1),
      with_alpha(style.text, 0.08),
    );
  }

  draw_text(
    surface,
    &title_font,
    "Overview settings",
    &layout.title,
    style.text,
    Align::Left,
  );
  if settings.unsaved > 0 {
    draw_text(
      surface,
      &small_font,
      &format!("{} unsaved", settings.unsaved),
      &layout.title,
      style.accent,
      Align::Right,
    );
  }

  for (line, rect) in &layout.lines {
    match *line {
      ListLine::Group(index) => {
        let Some(group) = settings.groups.get(index) else {
          continue;
        };
        // Its title sits low, near the rows it heads.
        let title = Rect::from_ltrb(
          rect.left + px(4.0),
          rect.top + px(6.0),
          rect.right,
          rect.bottom,
        );
        draw_text(
          surface,
          &group_font,
          &group.title.to_uppercase(),
          &title,
          with_alpha(style.subtext, 0.8),
          Align::Left,
        );
      }
      ListLine::Row(index) => {
        if let Some(row) = settings.row(index) {
          let is_selected = index == focus.selected;
          draw_setting_row(
            surface,
            (row, is_selected),
            rect,
            (&font, scale_factor),
            style,
          );
        }
      }
    }
  }

  draw_settings_scrollbar(surface, layout, scale_factor, style);
  draw_settings_footer(
    surface,
    focus,
    layout,
    (&small_font, hints),
    scale_factor,
    style,
  );
}
/// Draws the selected setting's help under the settings panel's list,
/// after why it is inert if it is, and the last note or the keys along
/// its bottom.
fn draw_settings_footer(
  surface: &mut Surface,
  focus: &SettingsFocus,
  layout: &SettingsLayout,
  (small_font, hints): (&Font, &str),
  scale_factor: f32,
  style: &OverviewStyle,
) {
  let settings = &focus.settings;
  let selected = settings.row(focus.selected);
  let inert = selected.and_then(|row| row.inert.as_deref());
  let help = selected.map_or("", |row| row.help.as_str());

  let mut help_rects = layout.help.as_slice();
  if let (Some(reason), Some((rect, rest))) =
    (inert, help_rects.split_first())
  {
    draw_text(
      surface,
      small_font,
      reason,
      rect,
      style.accent,
      Align::Left,
    );
    help_rects = rest;
  }
  let lines =
    wrapped(small_font, help, help_rects.len(), layout.list.width());
  for (text, rect) in lines.iter().zip(help_rects) {
    draw_text(
      surface,
      small_font,
      text,
      rect,
      with_alpha(style.subtext, 0.9),
      Align::Left,
    );
  }

  surface.canvas().stroke_line(
    (to_f32(layout.footer.left), to_f32(layout.footer.top)),
    (to_f32(layout.footer.right), to_f32(layout.footer.top)),
    scale_factor.max(1.0),
    with_alpha(style.text, 0.08),
  );
  let (note, color) = match &settings.note {
    Some(note) if note.is_error => (note.text.as_str(), SETTINGS_ERROR),
    Some(note) => (note.text.as_str(), style.accent),
    None => (hints, with_alpha(style.subtext, 0.8)),
  };
  draw_text(
    surface,
    small_font,
    note,
    &layout.footer,
    color,
    Align::Left,
  );
}
/// Draws setting `row` of the settings panel into `rect`: its key, a dot
/// if changed, and its value, between arrows while selected; dimmed while
/// inert.
fn draw_setting_row(
  surface: &mut Surface,
  (row, is_selected): (&crate::OverviewSettingRow, bool),
  rect: &Rect,
  (font, scale_factor): (&Font, f32),
  style: &OverviewStyle,
) {
  let px = |length: f32| round(length * scale_factor);
  let ((before, after), value) = value_parts(rect, scale_factor);

  if is_selected {
    let highlight = Rect::from_ltrb(
      rect.left - px(6.0),
      rect.top + px(1.0),
      rect.right + px(6.0),
      rect.bottom - px(1.0),
    );
    surface.canvas().fill_rounded_rect(
      &highlight,
      px(8.0),
      with_alpha(style.accent, 0.18),
    );
    for (arrow, is_forward) in [(&before, false), (&after, true)] {
      draw_chevron(surface, arrow, is_forward, scale_factor, style.accent);
    }
  }

  if row.is_changed {
    let size = px(6.0).max(2);
    let dot = Rect::from_xy(
      rect.left + px(2.0),
      rect.top + (rect.height() - size) / 2,
      size,
      size,
    );
    surface
      .canvas()
      .fill_rounded_rect(&dot, size / 2, style.accent);
  }

  let label = Rect::from_ltrb(
    rect.left + px(14.0),
    rect.top,
    before.left - px(8.0),
    rect.bottom,
  );
  let opacity = if row.inert.is_some() { 0.45 } else { 1.0 };
  let text = if is_selected {
    fade(style.text, opacity)
  } else {
    with_alpha(style.text, 0.82 * opacity)
  };
  draw_text(surface, font, &row.label, &label, text, Align::Left);

  let mut value = value;
  if let Some(swatch) = row.swatch {
    let size = px(12.0);
    let chip = Rect::from_xy(
      value.left + px(2.0),
      value.top + (value.height() - size) / 2,
      size,
      size,
    );
    let mut canvas = surface.canvas();
    canvas.fill_rounded_rect(&chip, px(3.0), swatch);
    canvas.stroke_rounded_rect(
      &chip,
      px(3.0),
      px(1.0).max(1),
      with_alpha(style.text, 0.3),
    );
    value = Rect::from_ltrb(
      chip.right + px(4.0),
      value.top,
      value.right,
      value.bottom,
    );
  }
  let value_color = if row.is_changed {
    fade(style.accent, opacity)
  } else {
    text
  };
  draw_text(
    surface,
    font,
    &row.value,
    &value,
    value_color,
    Align::Center,
  );
}

/// Draws an arrow head pointing back, or on when `is_forward`, centered
/// in `rect`.
fn draw_chevron(
  surface: &mut Surface,
  rect: &Rect,
  is_forward: bool,
  scale_factor: f32,
  color: Color,
) {
  let center = (
    to_f32(rect.left + rect.right) / 2.0,
    to_f32(rect.top + rect.bottom) / 2.0,
  );
  let reach = 4.0 * scale_factor;
  let (tip, tail) = if is_forward {
    (center.0 + reach / 2.0, center.0 - reach / 2.0)
  } else {
    (center.0 - reach / 2.0, center.0 + reach / 2.0)
  };
  let thickness = 1.6 * scale_factor;
  let mut canvas = surface.canvas();
  canvas.stroke_line(
    (tail, center.1 - reach),
    (tip, center.1),
    thickness,
    color,
  );
  canvas.stroke_line(
    (tip, center.1),
    (tail, center.1 + reach),
    thickness,
    color,
  );
}

/// Draws a thin bar along the list's right edge showing which part of it
/// shows, when not all of it does.
fn draw_settings_scrollbar(
  surface: &mut Surface,
  layout: &SettingsLayout,
  scale_factor: f32,
  style: &OverviewStyle,
) {
  if layout.is_scrolled() == (false, false) || layout.line_count == 0 {
    return;
  }

  let track = to_f32(layout.list.height());
  #[allow(clippy::cast_precision_loss)]
  let (first, shown, count) = (
    layout.first as f32,
    layout.lines.len() as f32,
    layout.line_count as f32,
  );
  let top = to_f32(layout.list.top) + track * first / count;
  let height = (track * shown / count).max(12.0 * scale_factor);
  let width = round(3.0 * scale_factor).max(2);
  let right = surface.width - round(6.0 * scale_factor);
  let thumb =
    Rect::from_ltrb(right - width, round(top), right, round(top + height));
  surface.canvas().fill_rounded_rect(
    &thumb,
    width / 2,
    with_alpha(style.text, 0.25),
  );
}

/// `text` broken at spaces into at most `count` lines `width` wide in
/// `font`, the last taking what is left.
fn wrapped(
  font: &Font,
  text: &str,
  count: usize,
  width: i32,
) -> Vec<String> {
  let mut lines = Vec::new();
  let mut words = text.split_whitespace().peekable();

  while lines.len() + 1 < count {
    let mut line = String::new();
    while let Some(word) = words.peek() {
      let candidate = if line.is_empty() {
        (*word).to_string()
      } else {
        format!("{line} {word}")
      };
      if !line.is_empty() && text_width(font, &candidate) > width {
        break;
      }
      line = candidate;
      words.next();
    }
    if line.is_empty() {
      break;
    }
    lines.push(line);
  }

  let rest = words.collect::<Vec<_>>().join(" ");
  if !rest.is_empty() {
    lines.push(rest);
  }
  lines
}

/// Draws a window title on a strip along the bottom of `rect`, if `rect`
/// has room for one. `metrics` is the strip's height, font size and text
/// inset.
fn draw_caption(
  surface: &mut Surface,
  fonts: &mut Fonts,
  title: &str,
  rect: &Rect,
  (height, font_size, inset): (f32, f32, f32),
  style: &OverviewStyle,
  opacity: f32,
) {
  // A sliver of a window has no room for a title.
  let has_room = to_f32(rect.height()) > height * 2.4
    && to_f32(rect.width()) > font_size * 6.7;
  if !has_room {
    return;
  }

  let strip = Rect::from_ltrb(
    rect.left,
    rect.bottom - round(height),
    rect.right,
    rect.bottom,
  );
  surface.canvas().fill_rounded_rect(
    &strip,
    0,
    fade(style.caption, opacity),
  );

  let inset = round(inset);
  draw_text(
    surface,
    &fonts.get(font_size, false),
    title,
    &Rect::from_ltrb(
      strip.left + inset,
      strip.top,
      strip.right - inset,
      strip.bottom,
    ),
    fade(style.text, opacity),
    Align::Left,
  );
}

#[allow(clippy::cast_possible_truncation)]
fn round(length: f32) -> i32 {
  length.round() as i32
}

#[allow(clippy::cast_precision_loss)]
fn to_f32(pixels: i32) -> f32 {
  pixels as f32
}

/// Width at most, shadow reach, field height, list padding, row height,
/// footer height and corner radius of the search box, in logical pixels.
const SPOTLIGHT: (f32, f32, f32, f32, f32, f32, f32) =
  (560.0, 24.0, 56.0, 6.0, 48.0, 38.0, 16.0);

/// Side padding of the search box's field, footer and rows, the size of a
/// row's app icon, and the gap after it, in logical pixels.
const SPOTLIGHT_INNER: (f32, f32, f32) = (18.0, 24.0, 12.0);

/// Width of the search box while it shows its field alone, in logical
/// pixels.
const SPOTLIGHT_FIELD_WIDTH: f32 = 420.0;

/// The keys the search box's footer names, and what each does.
const SPOTLIGHT_HINTS: [(&str, &str); 3] = [
  ("\u{2191} \u{2193}", "step and show"),
  ("Enter", "go"),
  ("Esc", "clear"),
];

/// Pixel size of the search box for `search`, at most `max_width` wide,
/// with room around it for its shadow.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn spotlight_size(
  search: &SearchField,
  scale_factor: f32,
  max_width: f32,
) -> (i32, i32) {
  let px = |length: f32| length * scale_factor;
  let (width, shadow, field, list_padding, row, footer, _) = SPOTLIGHT;
  let (width, height) = if search.lists {
    let rows = search.results.len().max(1) as f32;
    let list = 1.0 + 2.0 * list_padding + rows * row + 1.0 + footer;
    (width, field + list)
  } else {
    (SPOTLIGHT_FIELD_WIDTH, field)
  };
  let width = px(width).min(max_width - px(2.0 * 16.0)).max(px(240.0));

  (
    round(width + px(2.0 * shadow)),
    round(px(height + 2.0 * shadow)),
  )
}

/// How far the search box's picture reaches past the box on each side,
/// for its shadow, in pixels.
pub(crate) fn spotlight_margin(scale_factor: f32) -> f32 {
  SPOTLIGHT.1 * scale_factor
}

/// Draws the search box into `surface`: the query and which match the
/// list is on, a row per listed match (its app's icon, its title and
/// process with what matched lit in the search color, and its
/// workspace), and the keys that work on it. Returns each row's rect and
/// window.
#[allow(clippy::too_many_lines)]
pub(crate) fn draw_spotlight(
  surface: &mut Surface,
  search: &SearchField,
  scale_factor: f32,
  style: &OverviewStyle,
  notify: (HWND, u32),
) -> Vec<(Rect, isize)> {
  let px = |length: f32| round(length * scale_factor);
  let (_, shadow, field_height, list_padding, row_height, footer, radius) =
    SPOTLIGHT;
  let (padding, icon_size, icon_gap) = SPOTLIGHT_INNER;
  surface.pixels().fill(0);

  let card = Rect::from_ltrb(
    px(shadow),
    px(shadow),
    surface.width - px(shadow),
    surface.height - px(shadow),
  );
  {
    let mut canvas = surface.canvas();
    canvas.fill_shadow_around(
      &card,
      &card,
      px(radius),
      shadow * scale_factor,
      Color {
        r: 0,
        g: 0,
        b: 0,
        a: 140,
      },
    );
    canvas.fill_rounded_rect(
      &card,
      px(radius),
      with_alpha(style.card, 0.97),
    );
    canvas.stroke_rounded_rect(
      &card,
      px(radius),
      px(1.0).max(1),
      with_alpha(style.text, 0.08),
    );
  }

  let mut fonts = Fonts::new(&style.font_family);
  let query_font = fonts.get(17.0 * scale_factor, false);
  let small = fonts.get(12.0 * scale_factor, false);
  let title_font = fonts.get(14.0 * scale_factor, false);
  let title_bold = fonts.get(14.0 * scale_factor, true);
  let detail_font = fonts.get(11.5 * scale_factor, false);
  let detail_bold = fonts.get(11.5 * scale_factor, true);
  let key_font = fonts.get(11.0 * scale_factor, true);
  let icon = ICON_FAMILIES
    .into_iter()
    .find(|family| is_installed(family))
    .map(|family| Fonts::new(family).get(16.0 * scale_factor, false));

  // The field: the search icon, the query with its caret, the count.
  let field =
    Rect::from_xy(card.left, card.top, card.width(), px(field_height));
  let mut left = field.left + px(padding);
  if let Some(icon) = &icon {
    let width = text_width(icon, SEARCH_GLYPH);
    let rect = Rect::from_xy(left, field.top, width, field.height());
    let color = with_alpha(style.subtext, 0.8);
    draw_text(surface, icon, SEARCH_GLYPH, &rect, color, Align::Left);
    left += width + px(icon_gap);
  }
  let hits = search_hits(search);
  let hits_width = text_width(&small, &hits);
  let right = field.right - px(padding);
  let query_rect = Rect::from_ltrb(
    left,
    field.top,
    right - hits_width - px(icon_gap),
    field.bottom,
  );
  draw_text(
    surface,
    &query_font,
    &search.query,
    &query_rect,
    style.text,
    Align::Left,
  );
  draw_text(
    surface,
    &small,
    &hits,
    &Rect::from_ltrb(right - hits_width, field.top, right, field.bottom),
    with_alpha(style.subtext, 0.85),
    Align::Right,
  );
  let caret_height = px(20.0);
  let caret = Rect::from_xy(
    (left + text_width(&query_font, &search.query)).min(query_rect.right),
    field.top + (field.height() - caret_height) / 2,
    px(1.5).max(1),
    caret_height,
  );
  surface.canvas().fill_rounded_rect(
    &caret,
    0,
    with_alpha(style.accent, 0.9),
  );
  if !search.lists {
    return Vec::new();
  }

  let rule = |surface: &mut Surface, top: i32| {
    let line = Rect::from_xy(card.left, top, card.width(), px(1.0).max(1));
    surface.canvas().fill_rounded_rect(
      &line,
      0,
      with_alpha(style.text, 0.08),
    );
  };
  rule(surface, field.bottom);

  // The list, or what it would say.
  let list_top = field.bottom + px(1.0).max(1) + px(list_padding);
  let row_left = card.left + px(list_padding);
  let row_right = card.right - px(list_padding);
  let mut rows = Vec::new();

  if search.results.is_empty() {
    let rect = Rect::from_ltrb(
      row_left,
      list_top,
      row_right,
      list_top + px(row_height),
    );
    draw_text(
      surface,
      &title_font,
      "No windows match",
      &rect,
      with_alpha(style.subtext, 0.8),
      Align::Center,
    );
  }

  for (offset, result) in search.results.iter().enumerate() {
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let top = list_top + offset as i32 * px(row_height);
    let row =
      Rect::from_ltrb(row_left, top, row_right, top + px(row_height));
    rows.push((row.clone(), result.hwnd));

    if search.current == Some(search.first + offset) {
      let mut canvas = surface.canvas();
      canvas.fill_rounded_rect(&row, px(10.0), style.surface);
      canvas.stroke_rounded_rect(
        &row,
        px(10.0),
        px(1.0).max(1),
        with_alpha(style.accent, 0.9),
      );
    }

    let inner_left = row.left + px(padding - list_padding);
    let icon_rect = Rect::from_xy(
      inner_left,
      row.top + (row.height() - px(icon_size)) / 2,
      px(icon_size),
      px(icon_size),
    );
    draw_window_icon(surface, result.hwnd, &icon_rect, 1.0, notify);

    // The workspace it is on, as a chip at the end.
    let chip_padding = px(8.0);
    let chip_width =
      text_width(&detail_font, &result.workspace) + 2 * chip_padding;
    let chip_height = px(22.0);
    let chip = Rect::from_xy(
      row.right - px(padding - list_padding) - chip_width,
      row.top + (row.height() - chip_height) / 2,
      chip_width,
      chip_height,
    );
    surface.canvas().fill_rounded_rect(
      &chip,
      px(6.0),
      with_alpha(style.text, 0.07),
    );
    draw_text(
      surface,
      &detail_font,
      &result.workspace,
      &chip,
      style.subtext,
      Align::Center,
    );

    let text_left = icon_rect.right + px(icon_gap);
    let text_right = chip.left - px(icon_gap);
    let title = if result.title.is_empty() {
      &result.process_name
    } else {
      &result.title
    };
    draw_marked(
      surface,
      [&title_font, &title_bold],
      title,
      &search.query,
      &Rect::from_ltrb(
        text_left,
        row.top + px(5.0),
        text_right,
        row.top + px(26.0),
      ),
      [style.text, style.search],
    );
    draw_marked(
      surface,
      [&detail_font, &detail_bold],
      &result.process_name,
      &search.query,
      &Rect::from_ltrb(
        text_left,
        row.top + px(26.0),
        text_right,
        row.bottom - px(5.0),
      ),
      [style.subtext, style.search],
    );
  }

  // The keys that work on it.
  let footer_top = card.bottom - px(footer);
  rule(surface, footer_top - px(1.0).max(1));
  let mut left = card.left + px(padding);
  for (key, action) in SPOTLIGHT_HINTS {
    let cap_width = key_cap_width(&key_font, key, scale_factor);
    let cap = key_cap_rect(left, px(footer), cap_width, scale_factor);
    let cap =
      Rect::from_xy(left, footer_top + cap.top, cap_width, cap.height());
    draw_key_cap(surface, &cap, key, &key_font, scale_factor, style);
    left = cap.right + px(6.0);

    let width = text_width(&detail_font, action);
    draw_text(
      surface,
      &detail_font,
      action,
      &Rect::from_xy(left, footer_top, width, px(footer)),
      with_alpha(style.subtext, 0.9),
      Align::Left,
    );
    left += width + px(16.0);
  }

  rows
}

/// Draws `text` into `rect` in `fonts[0]` and `colors[0]`, with the first
/// part matching `query` (ignoring case) in `fonts[1]` and `colors[1]`.
fn draw_marked(
  surface: &mut Surface,
  fonts: [&Font; 2],
  text: &str,
  query: &str,
  rect: &Rect,
  colors: [Color; 2],
) {
  let marked = find_ignoring_case(text, query)
    .map(|range| vec![range])
    .or_else(|| find_letters_ignoring_case(text, query))
    .unwrap_or_default();

  // Plain and marked parts in turn, from the start.
  let mut parts = Vec::with_capacity(marked.len() * 2 + 1);
  let mut at = 0;
  for (start, end) in marked {
    parts.push((&text[at..start], 0));
    parts.push((&text[start..end], 1));
    at = end;
  }
  parts.push((&text[at..], 0));

  let mut left = rect.left;
  for (part, index) in parts {
    if part.is_empty() || left >= rect.right {
      continue;
    }
    let font = fonts[index];
    let part_rect =
      Rect::from_ltrb(left, rect.top, rect.right, rect.bottom);
    draw_text(surface, font, part, &part_rect, colors[index], Align::Left);
    left += text_width(font, part);
  }
}

/// Byte range of the first part of `text` equal to `query` ignoring case,
/// on character boundaries of `text`.
pub(crate) fn find_ignoring_case(
  text: &str,
  query: &str,
) -> Option<(usize, usize)> {
  if query.is_empty() {
    return None;
  }
  let query = query
    .chars()
    .flat_map(char::to_lowercase)
    .collect::<Vec<_>>();

  text.char_indices().find_map(|(start, _)| {
    let mut wanted = query.iter();
    for (offset, char) in text[start..].char_indices() {
      for lower in char.to_lowercase() {
        if wanted.next() != Some(&lower) {
          return None;
        }
      }
      if wanted.len() == 0 {
        return Some((start, start + offset + char.len_utf8()));
      }
    }
    None
  })
}

/// Byte ranges of the letters of `query` in `text` in order, ignoring
/// case, the first of each, as a search matching them with gaps has it.
fn find_letters_ignoring_case(
  text: &str,
  query: &str,
) -> Option<Vec<(usize, usize)>> {
  let query = query
    .chars()
    .flat_map(char::to_lowercase)
    .collect::<Vec<_>>();
  if query.is_empty() {
    return None;
  }

  let mut ranges = Vec::new();
  let mut wanted = 0;
  for (start, char) in text.char_indices() {
    let lower = char.to_lowercase().collect::<Vec<_>>();
    if query[wanted..].starts_with(&lower) {
      ranges.push((start, start + char.len_utf8()));
      wanted += lower.len();
      if wanted == query.len() {
        return Some(ranges);
      }
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use windows::Win32::Foundation::HWND;

  use super::{
    draw_search, draw_spotlight, find_ignoring_case,
    find_letters_ignoring_case, round, search_hits, spotlight_size,
    SPOTLIGHT,
  };
  use crate::{
    overview::state::{SearchField, SearchResult},
    surface::Surface,
    Color, OverviewStyle,
  };

  #[test]
  fn the_search_field_says_which_match_is_picked() {
    let field = |query: &str, hits, current| SearchField {
      query: query.to_string(),
      hits,
      current,
      ..SearchField::default()
    };

    assert_eq!(search_hits(&field("", 0, None)), "");
    assert_eq!(search_hits(&field("zz", 0, None)), "No matches");
    assert_eq!(search_hits(&field("te", 5, Some(1))), "2 of 5");
    assert_eq!(search_hits(&field("te", 1, Some(0))), "1 of 1");

    // With the cursor on none of them, e.g. on a window pointed at.
    assert_eq!(search_hits(&field("te", 5, None)), "5 matches");
    assert_eq!(search_hits(&field("te", 1, None)), "1 match");
  }

  /// With nothing typed, and with a query: an empty query must not reach
  /// the text measuring, which crashed on it.
  #[test]
  fn draws_a_search_with_and_without_a_query() {
    let color = Color {
      r: 205,
      g: 214,
      b: 244,
      a: 255,
    };
    let style = OverviewStyle {
      wallpaper: crate::OverviewWallpaper {
        style: crate::OverviewWallpaperStyle::default(),
        color,
        padding: 32.0,
        shadow: true,
        blur: 30.0,
        tint: color,
      },
      accent: color,
      card: color,
      corner_radius: 14.0,
      surface: color,
      caption: color,
      text: color,
      subtext: color,
      search: color,
      font_family: "Segoe UI".to_string(),
      zoom_style: crate::OverviewZoomStyle::default(),
      open_curve: crate::OverviewCurve::default(),
      close_curve: crate::OverviewCurve::default(),
      chrome_from: 0.8,
      open_duration_ms: 200,
      close_duration_ms: 200,
      switch_style: crate::OverviewSwitchStyle::default(),
      switch_duration_ms: 300,
      highlight_duration_ms: 170,
      bounce: 0.25,
      search_pace: crate::OverviewSpringPace {
        settle_ms: 300.0,
        bounce: 0.25,
      }
      .into(),
      effects: crate::OverviewEffects::default(),
      window_highlight: crate::OverviewWindowHighlight::default(),
      layouts: crate::OverviewNamedLayout::defaults(),
      search_hint: true,
      particles: crate::ParticleLook::default(),
      v2: crate::OverviewV2Style::default(),
    };
    let searching = SearchField {
      query: "term".to_string(),
      hits: 3,
      current: Some(1),
      results: vec![SearchResult {
        hwnd: 1,
        title: "Terminal".to_string(),
        process_name: "WindowsTerminal.exe".to_string(),
        workspace: "1".to_string(),
      }],
      first: 0,
      lists: true,
    };
    let no_match = SearchField {
      query: "zzz".to_string(),
      lists: true,
      ..SearchField::default()
    };
    let field_only = SearchField {
      lists: false,
      results: Vec::new(),
      ..searching.clone()
    };

    for search in [SearchField::default(), searching.clone()] {
      let mut surface = Surface::new(1920, 36).expect("surface");
      draw_search(&mut surface, &search, false, 1.0, &style);
      assert!(surface.pixels().iter().any(|pixel| *pixel != 0));
    }

    // The field alone is only as tall as the field.
    let (_, listed_height) = spotlight_size(&searching, 1.0, 1920.0);
    let (_, field_height) = spotlight_size(&field_only, 1.0, 1920.0);
    assert!(field_height < listed_height);
    assert_eq!(field_height, round(SPOTLIGHT.2 + 2.0 * SPOTLIGHT.1));

    for search in [searching, no_match, field_only] {
      let (width, height) = spotlight_size(&search, 1.0, 1920.0);
      let mut surface = Surface::new(width, height).expect("surface");
      let rows = draw_spotlight(
        &mut surface,
        &search,
        1.0,
        &style,
        (HWND::default(), 0),
      );
      assert_eq!(rows.len(), search.results.len());
      assert!(surface.pixels().iter().any(|pixel| *pixel != 0));
    }
  }

  #[test]
  fn finds_a_query_ignoring_case() {
    assert_eq!(
      find_ignoring_case("Visual Studio Code", "code"),
      Some((14, 18))
    );
    assert_eq!(find_ignoring_case("code-review", "CODE"), Some((0, 4)));
    assert_eq!(find_ignoring_case("Ärger", "är"), Some((0, 3)));
    assert_eq!(find_ignoring_case("Terminal", "zz"), None);
    assert_eq!(find_ignoring_case("Terminal", ""), None);

    assert_eq!(
      find_letters_ignoring_case("Visual Studio Code", "vsc"),
      Some(vec![(0, 1), (2, 3), (14, 15)])
    );
    assert_eq!(
      find_letters_ignoring_case("Ärger", "äe"),
      Some(vec![(0, 2), (4, 5)])
    );
    assert_eq!(find_letters_ignoring_case("Terminal", "lt"), None);
    assert_eq!(find_letters_ignoring_case("Terminal", ""), None);
  }
}
