//! Painting the `F2` settings panel: its groups of settings, the selected
//! one's value and help, and a note or its keys along the bottom.

use crate::{
  overview::settings::{
    value_parts, ListLine, SettingsFocus, SettingsLayout,
  },
  surface::Surface,
  text::{draw_text, text_width, Align, Font, Fonts},
  Color, OverviewStyle, Rect,
};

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

/// Color of a note in the settings panel saying something went wrong.
const SETTINGS_ERROR: Color = Color {
  r: 0xf3,
  g: 0x8b,
  b: 0xa8,
  a: 0xff,
};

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

#[allow(clippy::cast_possible_truncation)]
fn round(length: f32) -> i32 {
  length.round() as i32
}

#[allow(clippy::cast_precision_loss)]
fn to_f32(pixels: i32) -> f32 {
  pixels as f32
}
