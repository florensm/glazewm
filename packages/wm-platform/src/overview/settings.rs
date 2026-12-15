//! The overview's settings panel: what the WM fills it with, what it asks
//! the WM to do, and where its parts go. The WM owns the settings; the
//! panel lists them and sends each change back, so the open overview
//! shows it at once, drawn as it always is.

use std::sync::Arc;

use crate::{Color, Rect};

/// The settings panel's contents, as the WM fills it: the settings of the
/// layout it shows and of the whole overview, with their values now.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewSettings {
  /// Index of the layout, of the style's, whose settings it lists.
  pub layout: usize,

  pub groups: Vec<OverviewSettingGroup>,

  /// How many settings differ from what the config files have.
  pub unsaved: usize,

  /// What the last save did, or why the last change couldn't be made.
  pub note: Option<OverviewSettingsNote>,
}

impl OverviewSettings {
  /// Every row, group after group.
  pub fn rows(&self) -> impl Iterator<Item = &OverviewSettingRow> {
    self.groups.iter().flat_map(|group| &group.rows)
  }

  /// How many rows it has.
  #[must_use]
  pub fn row_count(&self) -> usize {
    self.groups.iter().map(|group| group.rows.len()).sum()
  }

  /// Row `index`, counting group after group.
  #[must_use]
  pub fn row(&self, index: usize) -> Option<&OverviewSettingRow> {
    self.rows().nth(index)
  }

  /// Index of the row of setting `id`, if it lists it.
  #[must_use]
  pub fn index_of(&self, id: OverviewSettingId) -> Option<usize> {
    self.rows().position(|row| row.id == id)
  }
}

/// Settings listed under one title, e.g. the look's.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewSettingGroup {
  pub title: String,
  pub rows: Vec<OverviewSettingRow>,
}

/// A setting as the panel lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewSettingRow {
  pub id: OverviewSettingId,

  /// Its key in the config, e.g. `window_gap`.
  pub label: String,

  /// Its value as shown, e.g. `24 px` or `spread`.
  pub value: String,

  /// The color it is set to, for a color.
  pub swatch: Option<Color>,

  /// Whether it differs from what the config files have.
  pub is_changed: bool,

  /// What it does, shown while it is selected.
  pub help: String,

  /// Why it does nothing as the settings are, if it doesn't, e.g. only
  /// in a list. Drawn dimmed, the reason over its help.
  pub inert: Option<String>,
}

/// A setting, as the WM tells them apart. Means nothing to the panel.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct OverviewSettingId(pub u32);

/// A line along the bottom of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverviewSettingsNote {
  pub text: String,
  pub is_error: bool,
}

/// What the settings panel asks of the WM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewSettingsAction {
  /// It opened, or went on to another layout: it lists the settings of
  /// layout `layout`, of the style's, from now on.
  Show { layout: usize },

  /// It closed.
  Close,

  /// Change setting `id` by `steps` of it, back for a negative number:
  /// on to another choice, or a number up or down.
  Step { id: OverviewSettingId, steps: i32 },

  /// Put setting `id` back as the config files have it.
  Revert(OverviewSettingId),

  /// Put every setting back as the config files have them.
  RevertAll,

  /// Write the changed settings into the config files.
  Save,
}

/// What the panel shows on a screen: its contents and the selected row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsFocus {
  pub settings: Arc<OverviewSettings>,
  pub selected: usize,
}

/// A part of the panel that does something when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsPart {
  /// Row `index`: selects it.
  Row(usize),

  /// The arrow before or after the selected row's value (`true` after),
  /// which steps it.
  Arrow(bool),

  /// Anywhere else on the panel, which does nothing.
  Panel,
}

/// Width of the panel, its padding, title line, group title line, row
/// height, help line height and footer height, in logical pixels.
const PANEL: (f32, f32, f32, f32, f32, f32, f32) =
  (384.0, 18.0, 30.0, 28.0, 30.0, 17.0, 34.0);

/// Lines of help under the list, and the gap above them: room for two
/// of help under a row's reason to be inert.
const HELP_LINES: (usize, f32) = (3, 10.0);

/// Width of the value column, as a part of a row, and of each arrow in
/// it, in logical pixels.
const VALUE_COLUMN: (f32, f32) = (0.5, 24.0);

/// Space the panel keeps from the screen's edges, in logical pixels.
pub(crate) const SETTINGS_MARGIN: f32 = 24.0;

/// A line of the panel's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListLine {
  /// The title of group `index`.
  Group(usize),

  /// Row `index`, counting group after group.
  Row(usize),
}

/// Where the panel's parts go, in pixels from its top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsLayout {
  pub size: (i32, i32),
  pub title: Rect,

  /// The lines shown, top to bottom, and where each goes.
  pub lines: Vec<(ListLine, Rect)>,

  /// Where the list shows, and the first of its lines shown: scrolled to
  /// keep the selected row in view.
  pub list: Rect,
  pub first: usize,

  /// How many lines the list has, shown or not.
  pub line_count: usize,

  /// The selected row's arrows and the value between them, if shown.
  pub arrows: Option<(Rect, Rect)>,
  pub value: Option<Rect>,

  /// Each line of the selected row's help.
  pub help: Vec<Rect>,
  pub footer: Rect,
}

impl SettingsLayout {
  /// The panel listing `settings` at most `max_height` pixels tall, row
  /// `selected` in view, from line `first` if that keeps it there.
  pub fn new(
    settings: &OverviewSettings,
    selected: usize,
    first: usize,
    scale_factor: f32,
    max_height: i32,
  ) -> Self {
    let px = |length: f32| round(length * scale_factor);
    let (width, padding, title, group, row, help_line, footer) = PANEL;
    let (help_lines, help_gap) = HELP_LINES;
    let width = px(width);
    let padding = px(padding);

    let lines = list_lines(settings);
    let heights = lines
      .iter()
      .map(|line| match line {
        ListLine::Group(_) => px(group),
        ListLine::Row(_) => px(row),
      })
      .collect::<Vec<_>>();

    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let help_height = px(help_line) * help_lines as i32;
    let fixed =
      2 * padding + px(title) + px(help_gap) + help_height + px(footer);
    let full_list = heights.iter().sum::<i32>();
    let list_height = full_list.min((max_height - fixed).max(px(row)));

    let selected_line = lines
      .iter()
      .position(|line| *line == ListLine::Row(selected));
    let first =
      scrolled(&lines, &heights, first, selected_line, list_height);

    let inner = (padding, width - padding);
    let title_rect =
      Rect::from_ltrb(inner.0, padding, inner.1, padding + px(title));
    let list = Rect::from_ltrb(
      inner.0,
      title_rect.bottom,
      inner.1,
      title_rect.bottom + list_height,
    );

    let mut shown = Vec::new();
    let mut top = list.top;
    for (line, height) in lines.iter().zip(&heights).skip(first) {
      if top + height > list.bottom {
        break;
      }
      let rect = Rect::from_ltrb(list.left, top, list.right, top + height);
      shown.push((*line, rect));
      top += height;
    }

    let selected_rect = shown
      .iter()
      .find(|(line, _)| *line == ListLine::Row(selected))
      .map(|(_, rect)| rect.clone());
    let (arrows, value) = selected_rect
      .map(|rect| value_parts(&rect, scale_factor))
      .unzip();

    let help_top = list.bottom + px(help_gap);
    let help = (0..help_lines)
      .map(|line| {
        #[allow(
          clippy::cast_possible_truncation,
          clippy::cast_possible_wrap
        )]
        let top = help_top + px(help_line) * line as i32;
        Rect::from_ltrb(inner.0, top, inner.1, top + px(help_line))
      })
      .collect::<Vec<_>>();
    let footer_top = help_top + help_height;
    let footer_rect = Rect::from_ltrb(
      inner.0,
      footer_top,
      inner.1,
      footer_top + px(footer),
    );

    Self {
      size: (width, footer_rect.bottom + padding),
      title: title_rect,
      lines: shown,
      list,
      first,
      line_count: lines.len(),
      arrows,
      value,
      help,
      footer: footer_rect,
    }
  }

  /// What is at (`x`, `y`), from the panel's top-left corner, if on it.
  pub fn hit(&self, x: i32, y: i32) -> Option<SettingsPart> {
    let is_on = |rect: &Rect| {
      x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
    };
    if x < 0 || y < 0 || x >= self.size.0 || y >= self.size.1 {
      return None;
    }

    if let Some((before, after)) = &self.arrows {
      if is_on(before) {
        return Some(SettingsPart::Arrow(false));
      }
      if is_on(after) {
        return Some(SettingsPart::Arrow(true));
      }
    }

    let row = self.lines.iter().find_map(|(line, rect)| match line {
      ListLine::Row(index) if is_on(rect) => Some(*index),
      _ => None,
    });
    Some(row.map_or(SettingsPart::Panel, SettingsPart::Row))
  }

  /// Whether the list has lines out of view above or below.
  pub fn is_scrolled(&self) -> (bool, bool) {
    (
      self.first > 0,
      self.first + self.lines.len() < self.line_count,
    )
  }
}

/// The list's lines: each group's title, then its rows.
fn list_lines(settings: &OverviewSettings) -> Vec<ListLine> {
  let mut index = 0;
  let mut lines = Vec::new();
  for (group_index, group) in settings.groups.iter().enumerate() {
    lines.push(ListLine::Group(group_index));
    for _ in &group.rows {
      lines.push(ListLine::Row(index));
      index += 1;
    }
  }
  lines
}

/// The first line to show of `lines`, `heights` tall, in `height`, from
/// `first`: scrolled as little as keeps line `selected` in view, with its
/// group's title when it is the first of the group, and never past where
/// the last line reaches the bottom.
fn scrolled(
  lines: &[ListLine],
  heights: &[i32],
  first: usize,
  selected: Option<usize>,
  height: i32,
) -> usize {
  let last_first = (0..heights.len())
    .find(|&from| heights[from..].iter().sum::<i32>() <= height)
    .unwrap_or(heights.len().saturating_sub(1));
  let mut first = first.min(last_first);

  if let Some(selected) = selected {
    let top = match selected.checked_sub(1).map(|above| lines[above]) {
      Some(ListLine::Group(_)) => selected - 1,
      _ => selected,
    };
    if top < first {
      first = top;
    }
    while first < selected
      && heights[first..=selected].iter().sum::<i32>() > height
    {
      first += 1;
    }
  }
  first
}

/// The arrows either side of a row's value, and the value between them.
pub(crate) fn value_parts(
  row: &Rect,
  scale_factor: f32,
) -> ((Rect, Rect), Rect) {
  let (part, arrow) = VALUE_COLUMN;
  let arrow = round(arrow * scale_factor);
  #[allow(clippy::cast_precision_loss)]
  let width = round(row.width() as f32 * part);
  let left = row.right - width;

  let before = Rect::from_ltrb(left, row.top, left + arrow, row.bottom);
  let after =
    Rect::from_ltrb(row.right - arrow, row.top, row.right, row.bottom);
  let value =
    Rect::from_ltrb(before.right, row.top, after.left, row.bottom);
  ((before, after), value)
}

#[allow(clippy::cast_possible_truncation)]
fn round(length: f32) -> i32 {
  length.round() as i32
}

#[cfg(test)]
mod tests {
  use super::*;

  fn settings(groups: &[usize]) -> OverviewSettings {
    let mut id = 0;
    OverviewSettings {
      layout: 0,
      groups: groups
        .iter()
        .map(|&rows| OverviewSettingGroup {
          title: "Group".to_string(),
          rows: (0..rows)
            .map(|_| {
              id += 1;
              OverviewSettingRow {
                id: OverviewSettingId(id),
                label: format!("setting_{id}"),
                value: "on".to_string(),
                swatch: None,
                is_changed: false,
                help: String::new(),
                inert: None,
              }
            })
            .collect(),
        })
        .collect(),
      unsaved: 0,
      note: None,
    }
  }

  fn shown_rows(layout: &SettingsLayout) -> Vec<usize> {
    layout
      .lines
      .iter()
      .filter_map(|(line, _)| match line {
        ListLine::Row(index) => Some(*index),
        ListLine::Group(_) => None,
      })
      .collect()
  }

  #[test]
  fn shows_every_line_when_there_is_room() {
    let settings = settings(&[3, 2]);
    let layout = SettingsLayout::new(&settings, 0, 0, 1.0, 2000);

    assert_eq!(layout.lines.len(), 7);
    assert_eq!(shown_rows(&layout), [0, 1, 2, 3, 4]);
    assert_eq!(layout.is_scrolled(), (false, false));
    assert_eq!(layout.size.0, 384);
    // Lines follow one another down the list.
    for pair in layout.lines.windows(2) {
      assert_eq!(pair[0].1.bottom, pair[1].1.top);
    }
  }

  #[test]
  fn scrolls_as_little_as_keeps_the_selection_in_view() {
    let settings = settings(&[10, 10]);
    // Room for a group's title and eight rows.
    let height = 2 * 18 + 30 + 10 + 2 * 17 + 34 + 28 + 8 * 30;

    let layout = SettingsLayout::new(&settings, 0, 0, 1.0, height);
    assert_eq!(layout.first, 0);
    assert_eq!(layout.is_scrolled(), (false, true));

    // Down to row 9, the last of the first group.
    let layout =
      SettingsLayout::new(&settings, 9, layout.first, 1.0, height);
    assert_eq!(shown_rows(&layout).last(), Some(&9));

    // The first row of the next group brings its title along.
    let layout =
      SettingsLayout::new(&settings, 10, layout.first, 1.0, height);
    assert!(layout
      .lines
      .iter()
      .any(|(line, _)| *line == ListLine::Group(1)));
    assert_eq!(shown_rows(&layout).last(), Some(&10));

    // Back up, it only scrolls once the selection would leave the top.
    let first = layout.first;
    let layout = SettingsLayout::new(&settings, 8, first, 1.0, height);
    assert_eq!(layout.first, first);
    let layout =
      SettingsLayout::new(&settings, 0, layout.first, 1.0, height);
    assert_eq!(layout.first, 0);
  }

  #[test]
  fn never_scrolls_past_the_last_line() {
    let settings = settings(&[4]);
    let layout = SettingsLayout::new(&settings, 0, 99, 1.0, 2000);
    assert_eq!(layout.first, 0);
  }

  #[test]
  fn hits_rows_and_the_selected_rows_arrows() {
    let settings = settings(&[3]);
    let layout = SettingsLayout::new(&settings, 1, 0, 1.0, 2000);
    let (before, after) = layout.arrows.clone().expect("arrows of row 1");
    let row_of = |index: usize| {
      layout
        .lines
        .iter()
        .find(|(line, _)| *line == ListLine::Row(index))
        .map(|(_, rect)| rect.clone())
        .expect("a shown row")
    };

    assert_eq!(before.top, row_of(1).top);
    assert_eq!(after.right, row_of(1).right);
    assert_eq!(
      layout.hit(before.left + 2, before.top + 2),
      Some(SettingsPart::Arrow(false))
    );
    assert_eq!(
      layout.hit(after.left + 2, after.top + 2),
      Some(SettingsPart::Arrow(true))
    );

    let other = row_of(2);
    assert_eq!(
      layout.hit(other.right - 2, other.top + 2),
      Some(SettingsPart::Row(2))
    );
    assert_eq!(layout.hit(2, 2), Some(SettingsPart::Panel));
    assert_eq!(layout.hit(-1, 2), None);
    assert_eq!(layout.hit(2, layout.size.1), None);
  }

  #[test]
  fn scales_with_the_monitor() {
    let settings = settings(&[2]);
    let small = SettingsLayout::new(&settings, 0, 0, 1.0, 4000);
    let large = SettingsLayout::new(&settings, 0, 0, 2.0, 4000);
    assert_eq!(large.size.0, 2 * small.size.0);
    assert_eq!(large.size.1, 2 * small.size.1);
  }
}
