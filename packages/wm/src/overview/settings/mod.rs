//! The overview's settings panel, on the WM's side: each change goes
//! into the config the overview is drawn from, so the open overview shows
//! it at once, and a save writes the changes into the config files.

mod catalogue;

use std::sync::Arc;

use catalogue::{Group, Kind, Live, Setting, GENERAL, LAYOUT};
use serde_json::Value;
use wm_common::OverviewConfig;
use wm_platform::{
  Color, OverviewLayout, OverviewSettingGroup, OverviewSettingId,
  OverviewSettingRow, OverviewSettings, OverviewSettingsAction,
  OverviewSettingsNote,
};

use super::OpenOverview;
use crate::{
  config_edit::{self, SettingEdit},
  config_files,
  user_config::UserConfig,
};

/// Ids of the overview's own settings start here; a layout's take their
/// index in `LAYOUT`.
const GENERAL_BASE: u32 = 1 << 16;

/// The settings panel's state, across the overview's opens.
#[derive(Debug, Default)]
pub struct SettingsSession {
  /// Index of the layout whose settings the panel lists, while it is
  /// open.
  layout: Option<usize>,

  /// The overview's settings as the config files have them, taken at the
  /// first change since they were loaded or saved.
  saved: Option<OverviewConfig>,

  note: Option<OverviewSettingsNote>,
}

/// A setting, by whose it is.
#[derive(Clone, Copy)]
enum Target {
  Layout(&'static Setting<OverviewLayout>),
  General(&'static Setting<OverviewConfig>),
}

impl Target {
  fn of(id: OverviewSettingId) -> Option<Self> {
    match id.0.checked_sub(GENERAL_BASE) {
      Some(index) => GENERAL.get(index as usize).map(Self::General),
      None => LAYOUT.get(id.0 as usize).map(Self::Layout),
    }
  }
}

impl SettingsSession {
  /// The panel's contents, while it is open.
  pub fn panel(
    &self,
    config: &UserConfig,
    open: &OpenOverview,
  ) -> Option<Arc<OverviewSettings>> {
    let layout = self.layout?;
    let overview = &config.value.overview;
    let named = overview.layouts.0.get(layout)?;
    let saved = self.saved.as_ref();
    let saved_layout = saved
      .and_then(|saved| saved.layouts.0.get(layout))
      .map(|n| &n.layout);
    let layout_rows = LAYOUT
      .iter()
      .zip(0..)
      .map(|(setting, index)| {
        row(
          setting,
          OverviewSettingId(index),
          &named.layout,
          saved_layout,
          open,
        )
      })
      .collect();

    let mut groups = Vec::new();
    if Group::Layout.is_listed(overview.engine) {
      groups.push(OverviewSettingGroup {
        title: format!("{} · {}", Group::Layout.title(), named.name),
        rows: layout_rows,
      });
    }

    for group in Group::GENERAL
      .into_iter()
      .filter(|group| group.is_listed(overview.engine))
    {
      let rows = GENERAL
        .iter()
        .zip(GENERAL_BASE..)
        .filter(|(setting, _)| setting.group == group)
        .map(|(setting, id)| {
          row(setting, OverviewSettingId(id), overview, saved, open)
        })
        .collect::<Vec<_>>();

      if !rows.is_empty() {
        groups.push(OverviewSettingGroup {
          title: group.title().to_string(),
          rows,
        });
      }
    }

    Some(Arc::new(OverviewSettings {
      layout,
      groups,
      unsaved: self.changes(overview).len(),
      note: self.note.clone(),
    }))
  }

  /// Carries out `action`. Returns whether the overview's settings
  /// changed.
  pub fn act(
    &mut self,
    action: OverviewSettingsAction,
    config: &mut UserConfig,
  ) -> bool {
    self.note = None;

    match action {
      OverviewSettingsAction::Show { layout } => {
        self.layout = Some(layout);
        false
      }
      OverviewSettingsAction::Close => {
        self.close();
        false
      }
      OverviewSettingsAction::Step { id, steps } => {
        self.step(id, steps, &mut config.value.overview)
      }
      OverviewSettingsAction::Revert(id) => {
        self.revert(id, &mut config.value.overview)
      }
      OverviewSettingsAction::RevertAll => match self.saved.take() {
        Some(saved) => {
          config.value.overview = saved;
          true
        }
        None => false,
      },
      OverviewSettingsAction::Save => {
        self.note = Some(match self.save(config) {
          Ok(note) => note,
          Err(err) => {
            tracing::warn!("Failed to save overview settings: {err:#}");
            OverviewSettingsNote {
              text: format!("{err:#}"),
              is_error: true,
            }
          }
        });
        false
      }
    }
  }

  /// Takes in that the panel closed, with the overview or on its own.
  /// Unsaved changes stay, as the overview shows them.
  pub fn close(&mut self) {
    self.layout = None;
    self.note = None;
  }

  /// Takes in that the config was loaded again, which drops unsaved
  /// changes.
  pub fn forget_changes(&mut self) {
    self.saved = None;
    self.note = None;
  }

  /// Steps setting `id` of the shown layout or the overview, on to the
  /// first value that leaves the overview's settings usable.
  fn step(
    &mut self,
    id: OverviewSettingId,
    steps: i32,
    overview: &mut OverviewConfig,
  ) -> bool {
    let (Some(target), Some(layout)) = (Target::of(id), self.layout)
    else {
      return false;
    };
    let layouts = layout_names(overview);
    let candidates = match target {
      Target::Layout(setting) => {
        let Some(named) = overview.layouts.0.get(layout) else {
          return false;
        };
        candidates(setting, &named.layout, steps, &layouts)
      }
      Target::General(setting) => {
        candidates(setting, overview, steps, &layouts)
      }
    };

    let mut first_problem = None;
    for value in candidates {
      match with_value(overview, layout, target, value) {
        Ok(changed) => {
          self.change(overview, changed);
          return true;
        }
        Err(problem) => {
          first_problem.get_or_insert(problem);
        }
      }
    }

    self.note = first_problem.map(|text| OverviewSettingsNote {
      text,
      is_error: true,
    });
    false
  }

  /// Puts setting `id` of the shown layout or the overview back as the
  /// config files have it.
  fn revert(
    &mut self,
    id: OverviewSettingId,
    overview: &mut OverviewConfig,
  ) -> bool {
    let (Some(target), Some(layout), Some(saved)) =
      (Target::of(id), self.layout, self.saved.as_ref())
    else {
      return false;
    };
    let value = match target {
      Target::Layout(setting) => match saved.layouts.0.get(layout) {
        Some(named) => (setting.get)(&named.layout),
        None => return false,
      },
      Target::General(setting) => (setting.get)(saved),
    };

    match with_value(overview, layout, target, value) {
      Ok(changed) => {
        *overview = changed;
        true
      }
      Err(text) => {
        self.note = Some(OverviewSettingsNote {
          text,
          is_error: true,
        });
        false
      }
    }
  }

  /// Puts `changed` in place of `overview`, keeping what the config files
  /// have first.
  fn change(
    &mut self,
    overview: &mut OverviewConfig,
    changed: OverviewConfig,
  ) {
    let previous = std::mem::replace(overview, changed);
    self.saved.get_or_insert(previous);
  }

  /// The settings that differ from what the config files have, as edits
  /// writing them in.
  fn changes(&self, overview: &OverviewConfig) -> Vec<SettingEdit> {
    let Some(saved) = &self.saved else {
      return Vec::new();
    };
    let mut edits = Vec::new();

    for (named, saved_named) in
      overview.layouts.0.iter().zip(&saved.layouts.0)
    {
      for setting in LAYOUT {
        if let Some(value) =
          changed_text(setting, &named.layout, &saved_named.layout)
        {
          edits.push(edit(
            ["overview", "layouts", named.name.as_str()],
            setting.key,
            value,
          ));
        }
      }
    }

    for setting in GENERAL {
      if let Some(value) = changed_text(setting, overview, saved) {
        edits.push(edit(["overview"], setting.key, value));
      }
    }

    edits
  }

  /// Writes the changed settings into the config files, once sure that
  /// what they have is what was loaded and that they then load as shown.
  fn save(
    &mut self,
    config: &mut UserConfig,
  ) -> anyhow::Result<OverviewSettingsNote> {
    let edits = self.changes(&config.value.overview);
    let Some(saved) = self.saved.as_ref().filter(|_| !edits.is_empty())
    else {
      self.saved = None;
      return Ok(OverviewSettingsNote {
        text: "Nothing to save.".to_string(),
        is_error: false,
      });
    };

    let files = config_files::read_files(&config.path)?;
    if !is_same(&config_files::combine(&files)?.value.overview, saved)? {
      anyhow::bail!(
        "The config files changed since they were loaded; reload the \
         config first."
      );
    }

    let edited = config_edit::edited_files(&files, &edits)?;
    let loaded = config_files::combine(&with_edited(&files, &edited))?;
    if !is_same(&loaded.value.overview, &config.value.overview)? {
      anyhow::bail!(
        "The edited config files wouldn't load as shown; nothing was \
         written."
      );
    }

    if let Some(file) = edited
      .iter()
      .find(|file| !config_edit::is_writable(&file.path))
    {
      anyhow::bail!("{} can't be written to.", file_name(&file.path));
    }
    for file in &edited {
      config_edit::write_file(file)?;
    }

    tracing::info!("Saved {} overview settings.", edits.len());
    self.saved = None;
    config.value_str = loaded.value_str;

    let names = edited
      .iter()
      .map(|file| file_name(&file.path))
      .collect::<Vec<_>>()
      .join(", ");
    Ok(OverviewSettingsNote {
      text: format!("Saved to {names}."),
      is_error: false,
    })
  }
}

/// `files`, those of `edited` in place of their own.
fn with_edited(
  files: &[config_files::ConfigFile],
  edited: &[config_files::ConfigFile],
) -> Vec<config_files::ConfigFile> {
  files
    .iter()
    .map(|file| {
      edited
        .iter()
        .find(|edited| edited.path == file.path)
        .unwrap_or(file)
        .clone()
    })
    .collect()
}

/// `overview` with `value` set on `target`, of layout `layout` for a
/// layout's setting; or why it can't be.
fn with_value(
  overview: &OverviewConfig,
  layout: usize,
  target: Target,
  value: Value,
) -> Result<OverviewConfig, String> {
  let mut changed = overview.clone();
  let is_set = match target {
    Target::Layout(setting) => match changed.layouts.0.get_mut(layout) {
      Some(named) => (setting.set)(&mut named.layout, value),
      None => return Err("No such layout.".to_string()),
    },
    Target::General(setting) => (setting.set)(&mut changed, value),
  };

  if let Err(err) = is_set {
    return Err(format!("{err:#}"));
  }
  match changed.problem() {
    Some(problem) => Err(problem),
    None => Ok(changed),
  }
}

/// The row listing `setting` of `of`.
fn row<T: Clone>(
  setting: &Setting<T>,
  id: OverviewSettingId,
  of: &T,
  saved: Option<&T>,
  open: &OpenOverview,
) -> OverviewSettingRow {
  let value = (setting.get)(of);
  let shown = match &setting.kind {
    Kind::Toggle | Kind::LayoutName => shown(&value, ""),
    Kind::Number {
      step, unit, unset, ..
    } => match value.as_f64() {
      Some(number) => {
        format!("{}{}", number_text(number, *step), unit.suffix())
      }
      None => {
        unset.map_or_else(String::new, |(label, _)| label.to_string())
      }
    },
    Kind::Choice { options, unset }
    | Kind::Color { options, unset, .. } => {
      matched_option(setting, of, options).map_or_else(
        || shown(&value, unset),
        |(_, option)| shown(&option, unset),
      )
    }
  };

  let swatch = match &setting.kind {
    Kind::Color { live, .. } => match live {
      Some(Live::Accent) => Some(open.accent),
      Some(Live::Frame) => Some(open.frame_color),
      None => value.as_str().and_then(|hex| hex.parse::<Color>().ok()),
    },
    _ => None,
  };
  OverviewSettingRow {
    id,
    label: setting.key.to_string(),
    value: shown,
    swatch,
    is_changed: saved.is_some_and(|saved| (setting.get)(saved) != value),
    help: setting.help.to_string(),
    inert: (setting.inert)(of).map(str::to_string),
  }
}

/// The values stepping `setting` of `of` by `steps` tries, in order: the
/// next number, or the choices after (or before) the one it has.
fn candidates<T: Clone>(
  setting: &Setting<T>,
  of: &T,
  steps: i32,
  names: &[String],
) -> Vec<Value> {
  let value = (setting.get)(of);
  match &setting.kind {
    Kind::Toggle => value
      .as_bool()
      .map_or_else(Vec::new, |is_on| vec![Value::Bool(!is_on)]),
    Kind::Number {
      min,
      max,
      step,
      unset,
      ..
    } => stepped_number(
      value.as_f64(),
      steps,
      (*min, *max, *step),
      unset.map(|(_, fallback)| fallback(of)),
    )
    .into_iter()
    .collect(),
    Kind::Choice { options, .. } | Kind::Color { options, .. } => {
      let options = parsed(options);
      let at = options
        .iter()
        .position(|option| is_same_option(setting, of, option));
      cycled(&options, at, steps)
    }
    Kind::LayoutName => {
      let options = names
        .iter()
        .map(|name| Value::String(name.clone()))
        .collect::<Vec<_>>();
      let at = options.iter().position(|option| *option == value);
      cycled(&options, at, steps)
    }
  }
}

/// `options` after the one at `at`, going round, in the direction of
/// `steps`; all of them, from the end they start at, without one.
fn cycled(options: &[Value], at: Option<usize>, steps: i32) -> Vec<Value> {
  let count = options.len();
  if count == 0 || steps == 0 {
    return Vec::new();
  }
  let is_forward = steps > 0;

  let order: Vec<usize> = match at {
    Some(at) => (1..count)
      .map(|offset| {
        if is_forward {
          (at + offset) % count
        } else {
          (at + count - offset) % count
        }
      })
      .collect(),
    None if is_forward => (0..count).collect(),
    None => (0..count).rev().collect(),
  };

  order
    .into_iter()
    .map(|index| options[index].clone())
    .collect()
}

/// The number `steps` on from `current` on the grid of `step`, within
/// `min` and `max`; `null` below `min` for a setting that can be unset,
/// which steps up to `fallback`. `None` when it can't go further.
#[allow(clippy::cast_precision_loss)]
fn stepped_number(
  current: Option<f64>,
  steps: i32,
  (min, max, step): (f64, f64, f64),
  fallback: Option<f64>,
) -> Option<Value> {
  // Room for floats that land a hair off the grid, e.g. an `f32`'s 0.35.
  const SLACK: f64 = 1e-6;

  let Some(current) = current else {
    return fallback
      .filter(|_| steps > 0)
      .map(|fallback| number_value(fallback.clamp(min, max), step));
  };

  let at = current / step;
  let next = if steps > 0 {
    (at + SLACK).floor() + f64::from(steps)
  } else {
    (at - SLACK).ceil() + f64::from(steps)
  } * step;

  let next = if next < min - SLACK * step {
    if fallback.is_some() {
      return Some(Value::Null);
    }
    min
  } else {
    next.min(max)
  };

  ((next - current).abs() > SLACK * step).then(|| number_value(next, step))
}

/// `number` as a value of a setting stepped by `step`: an integer for a
/// whole step, which integer settings need, else rounded to its decimals.
#[allow(clippy::cast_possible_truncation)]
fn number_value(number: f64, step: f64) -> Value {
  let decimals = decimals(step);
  if decimals == 0 {
    Value::from(number.round() as i64)
  } else {
    let scale = 10_f64.powi(decimals);
    Value::from((number * scale).round() / scale)
  }
}

/// `number` as written for a setting stepped by `step`: to a decimal
/// more than the step, which an `f32` read back still rounds to, without
/// trailing zeros.
fn number_text(number: f64, step: f64) -> String {
  let decimals = usize::try_from(decimals(step) + 1).unwrap_or(1);
  let text = format!("{number:.decimals$}");
  let text = text.trim_end_matches('0').trim_end_matches('.');
  match text {
    "-0" | "" => "0".to_string(),
    text => text.to_string(),
  }
}

/// How many decimals `step` has, e.g. 2 for 0.05.
fn decimals(step: f64) -> i32 {
  let text = step.to_string();
  text.split_once('.').map_or(0, |(_, fraction)| {
    i32::try_from(fraction.len()).unwrap_or(0)
  })
}

/// The option of `options` that `setting` of `of` is set to, as written
/// in the catalogue and as a value.
fn matched_option<T: Clone>(
  setting: &Setting<T>,
  of: &T,
  options: &[&'static str],
) -> Option<(&'static str, Value)> {
  options.iter().find_map(|text| {
    let option = serde_json::from_str::<Value>(text).ok()?;
    is_same_option(setting, of, &option).then_some((*text, option))
  })
}

/// Whether `setting` of `of` is `option`, as its field reads it: e.g.
/// `"sparks"` is the list `["sparks"]`, and `"#89b4fa"` is `#89b4faff`.
fn is_same_option<T: Clone>(
  setting: &Setting<T>,
  of: &T,
  option: &Value,
) -> bool {
  let mut with_option = of.clone();
  if (setting.set)(&mut with_option, option.clone()).is_err() {
    return false;
  }

  let (current, wanted) = ((setting.get)(of), (setting.get)(&with_option));
  current == wanted
    || matches!(
      (as_color(&current), as_color(&wanted)),
      (Some(current), Some(wanted)) if current == wanted
    )
}

/// `value` as a color, if it is one written in hex.
fn as_color(value: &Value) -> Option<Color> {
  value
    .as_str()
    .filter(|text| text.starts_with('#'))
    .and_then(|hex| hex.parse::<Color>().ok())
}

/// The catalogue's options as values.
fn parsed(options: &[&str]) -> Vec<Value> {
  options
    .iter()
    .filter_map(|text| serde_json::from_str(text).ok())
    .collect()
}

/// `setting` of `of` as YAML, if it differs from `saved`'s.
fn changed_text<T: Clone>(
  setting: &Setting<T>,
  of: &T,
  saved: &T,
) -> Option<String> {
  let value = (setting.get)(of);
  if value == (setting.get)(saved) {
    return None;
  }
  match &setting.kind {
    Kind::Toggle | Kind::LayoutName => serde_json::to_string(&value).ok(),
    Kind::Number { step, .. } => Some(value.as_f64().map_or_else(
      || "null".to_string(),
      |number| number_text(number, *step),
    )),
    Kind::Choice { options, .. } | Kind::Color { options, .. } => {
      matched_option(setting, of, options)
        .map(|(text, _)| text.to_string())
        .or_else(|| serde_json::to_string(&value).ok())
    }
  }
}

/// An edit setting `key` under `parents` to `value`.
fn edit<const N: usize>(
  parents: [&str; N],
  key: &str,
  value: String,
) -> SettingEdit {
  SettingEdit {
    keys: parents
      .into_iter()
      .chain(key.split('.'))
      .map(str::to_string)
      .collect(),
    value,
  }
}

/// `value` as shown in the panel: `unset` for `null`.
fn shown(value: &Value, unset: &str) -> String {
  match value {
    Value::Null => unset.to_string(),
    Value::Bool(true) => "on".to_string(),
    Value::Bool(false) => "off".to_string(),
    Value::String(text) => text.clone(),
    Value::Array(items) if items.is_empty() => "none".to_string(),
    Value::Array(items) => items
      .iter()
      .map(|item| shown(item, unset))
      .collect::<Vec<_>>()
      .join(", "),
    // A color read from a file, as `{ file, key }`.
    Value::Object(fields) => match fields.get("key") {
      Some(Value::String(key)) => format!("{key} from a file"),
      _ => value.to_string(),
    },
    Value::Number(number) => number.to_string(),
  }
}

/// Whether the two read the same, as the config writes them.
fn is_same(
  a: &OverviewConfig,
  b: &OverviewConfig,
) -> anyhow::Result<bool> {
  Ok(serde_json::to_value(a)? == serde_json::to_value(b)?)
}

fn layout_names(overview: &OverviewConfig) -> Vec<String> {
  overview
    .layouts
    .0
    .iter()
    .map(|named| named.name.clone())
    .collect()
}

fn file_name(path: &std::path::Path) -> String {
  path.file_name().map_or_else(
    || path.display().to_string(),
    |name| name.to_string_lossy().into_owned(),
  )
}

#[cfg(test)]
mod tests {
  use std::path::{Path, PathBuf};

  use wm_common::{OverviewConfig, OverviewEngine, ParsedConfig};
  use wm_platform::{
    Color, OverviewLayout, OverviewSettingId, OverviewSettings,
    OverviewSettingsAction,
  };

  use super::{
    candidates, catalogue::Kind, layout_names, number_text,
    stepped_number, with_edited, OpenOverview, SettingsSession, Target,
    GENERAL, GENERAL_BASE, LAYOUT,
  };
  use crate::{
    config_edit,
    config_files::{self, ConfigFile},
    user_config::UserConfig,
  };

  /// A main config file with every layout named, but little else set.
  const MAIN: &str = "overview:\n  layout: \"expose\"\n  layouts:\n    \
                      activities:\n      windows: \"normal\"\n    stack:\n      \
                      workspaces: \"vertical\"\n      windows: \"normal\"\n    \
                      expose:\n      margin: 32\n";

  fn open() -> OpenOverview {
    let color = Color {
      r: 1,
      g: 2,
      b: 3,
      a: 255,
    };
    OpenOverview {
      accent: color,
      frame_color: color,
    }
  }

  fn config_of(files: &[ConfigFile]) -> UserConfig {
    let loaded = config_files::combine(files).expect("files that load");
    assert_eq!(loaded.unknown_keys, Vec::<String>::new());
    UserConfig::from_parsed(loaded.value)
  }

  fn main_file(contents: &str) -> ConfigFile {
    ConfigFile {
      path: PathBuf::from("config.yaml"),
      contents: contents.to_string(),
    }
  }

  /// Every setting's id.
  fn ids() -> impl Iterator<Item = OverviewSettingId> {
    (0..LAYOUT.len())
      .map(|index| OverviewSettingId(u32::try_from(index).unwrap_or(0)))
      .chain((0..GENERAL.len()).map(|index| {
        OverviewSettingId(GENERAL_BASE + u32::try_from(index).unwrap_or(0))
      }))
  }

  fn session_on(layout: usize) -> SettingsSession {
    let mut session = SettingsSession::default();
    let mut config = UserConfig::from_parsed(ParsedConfig::default());
    session.act(OverviewSettingsAction::Show { layout }, &mut config);
    session
  }

  fn panel(
    session: &SettingsSession,
    config: &UserConfig,
  ) -> OverviewSettings {
    session
      .panel(config, &open())
      .map(|panel| (*panel).clone())
      .expect("an open panel")
  }

  fn row_value(panel: &OverviewSettings, label: &str) -> (String, bool) {
    panel.rows().find(|row| row.label == label).map_or_else(
      || panic!("no row {label}"),
      |row| (row.value.clone(), row.is_changed),
    )
  }

  fn id_of(key: &str) -> OverviewSettingId {
    ids()
      .find(|id| match Target::of(*id) {
        Some(Target::Layout(setting)) => setting.key == key,
        Some(Target::General(setting)) => setting.key == key,
        None => false,
      })
      .unwrap_or_else(|| panic!("no setting {key}"))
  }

  #[test]
  fn every_option_is_one_its_setting_takes() {
    let overview = OverviewConfig::default();
    for setting in GENERAL {
      if let Kind::Choice { options, .. } | Kind::Color { options, .. } =
        &setting.kind
      {
        for option in *options {
          let value = serde_json::from_str(option).expect("JSON");
          let mut changed = overview.clone();
          assert!(
            (setting.set)(&mut changed, value).is_ok(),
            "{}: {option}",
            setting.key
          );
        }
      }
    }
    for setting in LAYOUT {
      if let Kind::Choice { options, .. } | Kind::Color { options, .. } =
        &setting.kind
      {
        for option in *options {
          let value = serde_json::from_str(option).expect("JSON");
          let mut changed = OverviewLayout::default();
          assert!(
            (setting.set)(&mut changed, value).is_ok(),
            "{}: {option}",
            setting.key
          );
        }
      }
    }
  }

  /// Each setting, stepped either way on each layout, saves into the
  /// files as the overview shows it, with no key the config ignores.
  #[test]
  fn every_step_saves_as_shown() {
    let files = vec![main_file(MAIN)];
    let base = config_of(&files);

    for layout in 0..base.value.overview.layouts.0.len() {
      for id in ids() {
        for steps in [1, -1, 5] {
          let mut config = config_of(&files);
          let mut session = session_on(layout);
          session
            .act(OverviewSettingsAction::Step { id, steps }, &mut config);

          let edits = session.changes(&config.value.overview);
          let edited =
            config_edit::edited_files(&files, &edits).expect("edits");
          let saved = config_of(&with_edited(&files, &edited));
          assert!(
            super::is_same(&saved.value.overview, &config.value.overview)
              .unwrap_or(false),
            "layout {layout}, {id:?} by {steps}: {edits:?}"
          );
        }
      }
    }
  }

  #[test]
  fn numbers_step_on_their_grid() {
    let grid = (8.0, 120.0, 4.0);
    let number = |value: Option<serde_json::Value>| {
      value.and_then(|value| value.as_f64())
    };

    assert_eq!(
      number(stepped_number(Some(30.0), 1, grid, None)),
      Some(32.0)
    );
    assert_eq!(
      number(stepped_number(Some(30.0), -1, grid, None)),
      Some(28.0)
    );
    assert_eq!(
      number(stepped_number(Some(32.0), 5, grid, None)),
      Some(52.0)
    );
    assert_eq!(
      number(stepped_number(Some(10.0), -5, grid, None)),
      Some(8.0)
    );
    assert_eq!(stepped_number(Some(120.0), 1, grid, None), None);
    assert_eq!(stepped_number(Some(8.0), -1, grid, None), None);

    // As an `f32` field reads 0.35.
    let fraction = (0.0, 0.8, 0.05);
    let bounce = f64::from(0.35_f32);
    assert_eq!(
      number(stepped_number(Some(bounce), 1, fraction, None)),
      Some(0.4)
    );
    assert_eq!(
      number(stepped_number(Some(bounce), -1, fraction, None)),
      Some(0.3)
    );

    // One that can be unset goes below its least to `null`, and back up
    // to what it then takes.
    let ms = (0.0, 1000.0, 20.0);
    assert_eq!(
      stepped_number(Some(0.0), -1, ms, Some(260.0)),
      Some(serde_json::Value::Null)
    );
    assert_eq!(
      number(stepped_number(None, 1, ms, Some(260.0))),
      Some(260.0)
    );
    assert_eq!(stepped_number(None, -1, ms, Some(260.0)), None);

    assert_eq!(number_text(bounce, 0.05), "0.35");
    assert_eq!(number_text(48.0, 4.0), "48");
    assert_eq!(number_text(0.0, 0.05), "0");
    assert_eq!(number_text(0.125, 0.05), "0.125");
  }

  #[test]
  fn choices_go_round_and_combine_with_every_other() {
    let mut config = config_of(&[main_file(MAIN)]);
    let expose = 2;
    let mut session = session_on(expose);
    let workspaces = id_of("workspaces");

    // From `top` back round to the lists, keeping the spread windows.
    session.act(
      OverviewSettingsAction::Step {
        id: workspaces,
        steps: -1,
      },
      &mut config,
    );
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "workspaces").0, "horizontal");
    assert_eq!(row_value(&shown, "windows").0, "spread");
    assert!(shown.note.is_none());

    // A list's windows spread too, over the selected workspace's card.
    let stack = 1;
    let mut session = session_on(stack);
    session.act(
      OverviewSettingsAction::Step {
        id: id_of("windows"),
        steps: 1,
      },
      &mut config,
    );
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "windows").0, "spread");
    assert!(shown.note.is_none());
    let letter_hints =
      shown.rows().find(|row| row.label == "letter_hints");
    assert!(letter_hints.is_some_and(|row| row.inert.is_none()));
  }

  #[test]
  fn v2_lists_its_own_settings_and_the_shared_ones() {
    let mut config = config_of(&[main_file(MAIN)]);
    config.value.overview.engine = OverviewEngine::V2;
    let session = session_on(0);

    let shown = panel(&session, &config);
    let titles = shown
      .groups
      .iter()
      .map(|group| group.title.as_str())
      .collect::<Vec<_>>();
    assert_eq!(titles, ["Overview v2", "Overview", "Look"]);
    assert_eq!(row_value(&shown, "v2.lean").0, "6\u{b0}");
    let inert = |label: &str| {
      shown
        .rows()
        .find(|row| row.label == label)
        .and_then(|row| row.inert.clone())
    };
    assert!(
      inert("search_hint").is_some_and(|why| why.contains("classic"))
    );
    assert_eq!(inert("look.corner_radius"), None);
  }

  #[test]
  fn the_panel_lists_every_setting_and_marks_changes() {
    let mut config = config_of(&[main_file(MAIN)]);
    let expose = 2;
    let mut session = session_on(expose);

    let shown = panel(&session, &config);
    assert_eq!(shown.groups[0].title, "Layout · expose");
    assert_eq!(row_value(&shown, "margin"), ("32 px".to_string(), false));
    // Every setting of the classic overview, those doing nothing as
    // things are dimmed, with why.
    let classic = GENERAL
      .iter()
      .filter(|setting| setting.group.is_listed(OverviewEngine::Classic))
      .count();
    assert_eq!(shown.row_count(), LAYOUT.len() + classic);
    let inert = |shown: &OverviewSettings, label: &str| {
      shown
        .rows()
        .find(|row| row.label == label)
        .and_then(|row| row.inert.clone())
    };
    assert!(inert(&shown, "zoom").is_some_and(|why| why.contains("list")));
    assert_eq!(inert(&shown, "window_gap"), None);
    assert!(inert(&shown, "wallpaper.blur").is_some());
    // The accent is the border color's until set.
    assert_eq!(row_value(&shown, "look.colors.accent").0, "border color");

    let margin = id_of("margin");
    let radius = id_of("look.corner_radius");
    session.act(
      OverviewSettingsAction::Step {
        id: margin,
        steps: 1,
      },
      &mut config,
    );
    session.act(
      OverviewSettingsAction::Step {
        id: radius,
        steps: -5,
      },
      &mut config,
    );
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "margin"), ("36 px".to_string(), true));
    assert_eq!(
      row_value(&shown, "look.corner_radius"),
      ("9 px".to_string(), true)
    );
    assert_eq!(shown.unsaved, 2);

    session.act(OverviewSettingsAction::Revert(margin), &mut config);
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "margin"), ("32 px".to_string(), false));
    assert_eq!(shown.unsaved, 1);

    session.act(OverviewSettingsAction::RevertAll, &mut config);
    assert_eq!(panel(&session, &config).unsaved, 0);
    assert!(
      (config.value.overview.look.corner_radius - 14.0).abs() < 1e-6
    );

    // Gone once closed, and once loaded again.
    session.act(OverviewSettingsAction::Close, &mut config);
    assert!(session.panel(&config, &open()).is_none());
  }

  /// Window features work on laid-out windows; on a list's cards only
  /// picking on release does.
  #[test]
  fn window_features_are_live_wherever_a_scene_shows_them() {
    let config = config_of(&[main_file(MAIN)]);
    let inert = |layout: usize, label: &str| {
      panel(&session_on(layout), &config)
        .rows()
        .find(|row| row.label == label)
        .and_then(|row| row.inert.clone())
    };
    let (activities, stack) = (0, 1);
    for label in ["window_titles", "letter_hints", "minimized_windows"] {
      assert_eq!(inert(activities, label), None, "{label}");
      assert!(inert(stack, label).is_some(), "{label}");
    }
    assert_eq!(inert(stack, "pick_on_release"), None);
    // A search spreads laid-out windows as `arrange` has them.
    assert_eq!(inert(activities, "arrange"), None);
  }

  #[test]
  fn layout_names_step_through_the_layouts() {
    let mut config = config_of(&[main_file(MAIN)]);
    let mut session = session_on(0);
    assert_eq!(
      layout_names(&config.value.overview),
      ["activities", "stack", "expose"]
    );

    session.act(
      OverviewSettingsAction::Step {
        id: id_of("layout"),
        steps: 1,
      },
      &mut config,
    );
    assert_eq!(config.value.overview.layout, "activities");
    assert!(candidates(
      match Target::of(id_of("layout")) {
        Some(Target::General(setting)) => setting,
        _ => panic!("a setting of the overview"),
      },
      &config.value.overview,
      0,
      &layout_names(&config.value.overview),
    )
    .is_empty());
  }

  /// A folder of its own for test `name`, with the sample config in it.
  fn sample_folder(name: &str) -> (PathBuf, UserConfig) {
    let folder = std::env::temp_dir()
      .join(format!("glazewm-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a test folder");
    let config = UserConfig::new(Some(folder.join("config.yaml")))
      .expect("the sample config");
    (folder, config)
  }

  fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("a config file")
  }

  #[test]
  fn saving_changes_only_the_changed_lines() {
    let (folder, mut config) = sample_folder("save");
    let overview_file = folder.join("overview.yaml");
    let before = read(&overview_file);
    let expose = config
      .value
      .overview
      .layouts
      .0
      .iter()
      .position(|named| named.name == "expose")
      .expect("the expose layout");
    let mut session = session_on(expose);

    for (key, steps) in [
      ("margin", 1),
      ("look.corner_radius", -2),
      ("animation.bounce", 3),
    ] {
      session.act(
        OverviewSettingsAction::Step {
          id: id_of(key),
          steps,
        },
        &mut config,
      );
    }
    session.act(OverviewSettingsAction::Save, &mut config);
    let shown = panel(&session, &config);
    assert_eq!(
      shown.note.as_ref().map(|note| note.text.as_str()),
      Some("Saved to overview.yaml.")
    );
    assert_eq!(shown.unsaved, 0);

    // `bounce` isn't in the sample, so goes after the animation's last
    // setting, before its closing comments.
    let after = read(&overview_file);
    let lines = after.lines().collect::<Vec<_>>();
    let bounce = lines
      .iter()
      .position(|line| *line == "    bounce: 0.15")
      .expect("bounce written");
    assert_eq!(lines[bounce - 1], "    chrome_from: 0.3");
    let changed = before
      .lines()
      .zip(lines.iter().enumerate().filter(|(at, _)| *at != bounce))
      .filter(|(before, (_, after))| before != *after)
      .map(|(_, (_, after))| after.trim())
      .collect::<Vec<_>>();
    assert_eq!(changed, ["margin: 36", "corner_radius: 12"]);
    assert_eq!(lines.len(), before.lines().count() + 1);

    let reloaded =
      UserConfig::new(Some(folder.join("config.yaml"))).expect("a config");
    assert!(super::is_same(
      &reloaded.value.overview,
      &config.value.overview
    )
    .unwrap_or(false));

    // Files changed behind its back aren't written over.
    session.act(
      OverviewSettingsAction::Step {
        id: id_of("margin"),
        steps: 1,
      },
      &mut config,
    );
    std::fs::write(
      &overview_file,
      after.replace("window_gap: 24", "window_gap: 20"),
    )
    .expect("a write");
    session.act(OverviewSettingsAction::Save, &mut config);
    let note = panel(&session, &config).note.expect("a note");
    assert!(
      note.is_error && note.text.contains("reload"),
      "{}",
      note.text
    );
    assert!(read(&overview_file).contains("margin: 36"));

    let _ = std::fs::remove_dir_all(&folder);
  }
}
