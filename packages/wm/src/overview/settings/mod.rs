//! The overview's settings panel, on the WM's side: each change goes
//! into the config the overview is drawn from, so the open overview shows
//! it at once, and a save writes the changes into the config files.

mod catalogue;

use std::sync::Arc;

use catalogue::{Group, Kind, Live, Setting, SETTINGS};
use serde_json::Value;
use wm_common::OverviewConfig;
use wm_platform::{
  Color, OverviewSettingGroup, OverviewSettingId, OverviewSettingRow,
  OverviewSettings, OverviewSettingsAction, OverviewSettingsNote,
};

use super::OpenOverview;
use crate::{
  config_edit::{self, SettingEdit},
  config_files,
  user_config::UserConfig,
};

/// The settings panel's state, across the overview's opens.
#[derive(Debug, Default)]
pub struct SettingsSession {
  /// Whether the panel is open.
  is_open: bool,

  /// The overview's settings as the config files have them, taken at the
  /// first change since they were loaded or saved.
  saved: Option<OverviewConfig>,

  note: Option<OverviewSettingsNote>,
}

/// The row choosing which of `overview.presets` the panel shows and
/// changes, past every setting's id.
const PRESET_ROW: OverviewSettingId = OverviewSettingId(u32::MAX);

/// The setting of `id`, its index in `SETTINGS`.
fn setting_of(
  id: OverviewSettingId,
) -> Option<&'static Setting<OverviewConfig>> {
  SETTINGS.get(usize::try_from(id.0).ok()?)
}

impl SettingsSession {
  /// The panel's contents, while it is open.
  pub fn panel(
    &self,
    config: &UserConfig,
    open: &OpenOverview,
  ) -> Option<Arc<OverviewSettings>> {
    if !self.is_open {
      return None;
    }
    let preset = open.preset.as_deref();
    let overview = config.value.overview.preset(preset);
    let saved = self.saved.as_ref();
    let presets = preset_row(&config.value.overview, preset).map(|row| {
      OverviewSettingGroup {
        title: "Preset".to_string(),
        rows: vec![row],
      }
    });
    let groups = presets
      .into_iter()
      .chain(Group::ALL.into_iter().map(|group| {
        OverviewSettingGroup {
          title: group.title().to_string(),
          rows: SETTINGS
            .iter()
            .zip(0..)
            .filter(|(setting, _)| setting.group == group)
            .map(|(setting, id)| {
              row(setting, OverviewSettingId(id), overview, saved, open)
            })
            .collect(),
        }
      }))
      .filter(|group| !group.rows.is_empty())
      .collect();

    Some(Arc::new(OverviewSettings {
      groups,
      unsaved: self.changes(overview, preset).len(),
      note: self.note.clone(),
    }))
  }

  /// Whether `overview`'s preset `preset`, the one it changes, has
  /// changes not saved.
  pub fn has_changes(
    &self,
    overview: &OverviewConfig,
    preset: Option<&str>,
  ) -> bool {
    !self.changes(overview.preset(preset), preset).is_empty()
  }

  /// Carries out `action` on `preset`, the preset of `overview.presets`
  /// the overview shows, which the panel can switch. Returns whether the
  /// overview's settings, or its preset, changed.
  pub fn act(
    &mut self,
    action: OverviewSettingsAction,
    config: &mut UserConfig,
    preset: &mut Option<String>,
  ) -> bool {
    self.note = None;

    match action {
      OverviewSettingsAction::Step { id, steps } if id == PRESET_ROW => {
        self.step_preset(&config.value.overview, preset, steps)
      }
      OverviewSettingsAction::Show => {
        self.is_open = true;
        false
      }
      OverviewSettingsAction::Close => {
        self.close();
        false
      }
      OverviewSettingsAction::Step { id, steps } => {
        let preset = preset.as_deref();
        self.step(id, steps, config.value.overview.preset_mut(preset))
      }
      OverviewSettingsAction::Revert(id) => {
        let preset = preset.as_deref();
        self.revert(id, config.value.overview.preset_mut(preset))
      }
      OverviewSettingsAction::RevertAll => match self.saved.take() {
        Some(saved) => {
          *config.value.overview.preset_mut(preset.as_deref()) = saved;
          true
        }
        None => false,
      },
      OverviewSettingsAction::Save => {
        self.note = Some(match self.save(config, preset.as_deref()) {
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
    self.is_open = false;
    self.note = None;
  }

  /// Takes in that the config was loaded again, which drops unsaved
  /// changes.
  pub fn forget_changes(&mut self) {
    self.saved = None;
    self.note = None;
  }

  /// Switches `preset` by `steps` through the overview's own settings and
  /// its presets, unless that would leave changes not saved behind.
  fn step_preset(
    &mut self,
    overview: &OverviewConfig,
    preset: &mut Option<String>,
    steps: i32,
  ) -> bool {
    if !self.is_open {
      return false;
    }
    if self.has_changes(overview, preset.as_deref()) {
      self.note = Some(OverviewSettingsNote {
        text: "Save or revert the changes before switching presets."
          .to_string(),
        is_error: true,
      });
      return false;
    }

    // A dock's preset opens as the dock, never in this overview.
    let docks = |name: &String| overview.preset(Some(name)).dock.is_some();
    let choices = std::iter::once(None)
      .chain(
        overview
          .resolved_presets
          .keys()
          .filter(|name| !docks(name))
          .cloned()
          .map(Some),
      )
      .collect::<Vec<_>>();
    let at = choices.iter().position(|choice| choice == preset);
    let Some(next) = stepped_choice(&choices, at, steps) else {
      return false;
    };
    let is_changed = next != preset;
    preset.clone_from(next);
    // Any changes were undone again; the next preset's start afresh.
    self.saved = None;
    is_changed
  }

  /// Steps setting `id` on to the first value that leaves the overview's
  /// settings usable.
  fn step(
    &mut self,
    id: OverviewSettingId,
    steps: i32,
    overview: &mut OverviewConfig,
  ) -> bool {
    let Some(setting) = setting_of(id).filter(|_| self.is_open) else {
      return false;
    };

    let mut first_problem = None;
    for value in candidates(setting, overview, steps) {
      match with_value(overview, setting, value) {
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

  /// Puts setting `id` back as the config files have it.
  fn revert(
    &mut self,
    id: OverviewSettingId,
    overview: &mut OverviewConfig,
  ) -> bool {
    let (Some(setting), Some(saved)) =
      (setting_of(id), self.saved.as_ref())
    else {
      return false;
    };

    match with_value(overview, setting, (setting.get)(saved)) {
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

  /// The settings of `overview`, preset `preset`'s if given, that differ
  /// from what the config files have, as edits writing them in.
  fn changes(
    &self,
    overview: &OverviewConfig,
    preset: Option<&str>,
  ) -> Vec<SettingEdit> {
    let Some(saved) = &self.saved else {
      return Vec::new();
    };
    SETTINGS
      .iter()
      .filter_map(|setting| {
        let value = changed_text(setting, overview, saved)?;
        Some(match preset {
          Some(name) => {
            edit(["overview", "presets", name], setting.key, value)
          }
          None => edit(["overview"], setting.key, value),
        })
      })
      .collect()
  }

  /// Writes the changed settings into the config files, once sure that
  /// what they have is what was loaded and that they then load as shown.
  fn save(
    &mut self,
    config: &mut UserConfig,
    preset: Option<&str>,
  ) -> anyhow::Result<OverviewSettingsNote> {
    let shown = config.value.overview.preset(preset);
    let edits = self.changes(shown, preset);
    let Some(saved) = self.saved.as_ref().filter(|_| !edits.is_empty())
    else {
      self.saved = None;
      return Ok(OverviewSettingsNote {
        text: "Nothing to save.".to_string(),
        is_error: false,
      });
    };

    let files = config_files::read_files(&config.path)?;
    let loaded = config_files::combine(&files)?.value.overview;
    if !is_same(loaded.preset(preset), saved)? {
      anyhow::bail!(
        "The config files changed since they were loaded; reload the \
         config first."
      );
    }

    let edited = config_edit::edited_files(&files, &edits)?;
    let loaded = config_files::combine(&with_edited(&files, &edited))?;
    let overview = &loaded.value.overview;
    if !is_same(overview.preset(preset), shown)? {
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
    // Its presets follow the overview's own settings as saved.
    config.value.overview = loaded.value.overview;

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

/// The row switching between the overview's own settings and its
/// presets, if it has any.
fn preset_row(
  overview: &OverviewConfig,
  preset: Option<&str>,
) -> Option<OverviewSettingRow> {
  if overview.resolved_presets.is_empty() {
    return None;
  }
  Some(OverviewSettingRow {
    id: PRESET_ROW,
    label: "preset".to_string(),
    value: preset.unwrap_or("none").to_string(),
    swatch: None,
    is_changed: false,
    help: "Which of overview.presets the overview shows, and this panel \
           changes and saves into; none for the overview's own settings. \
           overview.preset sets the one it opens with."
      .to_string(),
    inert: None,
  })
}

/// The choice `steps` from `at` in `choices`, going round; the first
/// for none yet.
fn stepped_choice<T>(
  choices: &[T],
  at: Option<usize>,
  steps: i32,
) -> Option<&T> {
  let count = i64::try_from(choices.len())
    .ok()
    .filter(|count| *count > 0)?;
  let at =
    at.map_or(0, |at| i64::try_from(at).unwrap_or(0) + i64::from(steps));
  choices.get(usize::try_from(at.rem_euclid(count)).ok()?)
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

/// `overview` with `value` set on `setting`; or why it can't be.
fn with_value(
  overview: &OverviewConfig,
  setting: &Setting<OverviewConfig>,
  value: Value,
) -> Result<OverviewConfig, String> {
  let mut changed = overview.clone();
  (setting.set)(&mut changed, value).map_err(|err| format!("{err:#}"))?;
  Ok(changed)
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
    Kind::Number { step, unit, .. } => value.as_f64().map_or_else(
      || shown(&value, ""),
      |number| format!("{}{}", number_text(number, *step), unit.suffix()),
    ),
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
) -> Vec<Value> {
  match &setting.kind {
    Kind::Number { min, max, step, .. } => stepped_number(
      (setting.get)(of).as_f64(),
      steps,
      (*min, *max, *step),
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
/// `min` and `max`. `None` when it can't go further.
fn stepped_number(
  current: Option<f64>,
  steps: i32,
  (min, max, step): (f64, f64, f64),
) -> Option<Value> {
  // Room for floats that land a hair off the grid, e.g. an `f32`'s 0.35.
  const SLACK: f64 = 1e-6;

  let current = current?;

  let at = current / step;
  let next = if steps > 0 {
    (at + SLACK).floor() + f64::from(steps)
  } else {
    (at - SLACK).ceil() + f64::from(steps)
  } * step;

  let next = next.clamp(min, max);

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

fn file_name(path: &std::path::Path) -> String {
  path.file_name().map_or_else(
    || path.display().to_string(),
    |name| name.to_string_lossy().into_owned(),
  )
}

#[cfg(test)]
mod tests {
  use std::path::{Path, PathBuf};

  use wm_common::{OverviewConfig, ParsedConfig};
  use wm_platform::{
    Color, OverviewSettingId, OverviewSettings, OverviewSettingsAction,
    OverviewTransition,
  };

  use super::{
    catalogue::{Kind, SETTINGS},
    number_text, stepped_number, with_edited, OpenOverview,
    SettingsSession,
  };
  use crate::{
    config_edit,
    config_files::{self, ConfigFile},
    user_config::UserConfig,
  };

  /// A main config file with a few settings of the overview set.
  const MAIN: &str =
    "overview:\n  transition: \"rise\"\n  margin: 32\n  look:\n    \
     corner_radius: 10\n";

  fn open() -> OpenOverview {
    OpenOverview {
      preset: None,
      accent: Color {
        r: 1,
        g: 2,
        b: 3,
        a: 255,
      },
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
    (0..SETTINGS.len()).map(|index| {
      OverviewSettingId(u32::try_from(index).unwrap_or(u32::MAX))
    })
  }

  fn shown_session() -> SettingsSession {
    let mut session = SettingsSession::default();
    let mut config = UserConfig::from_parsed(ParsedConfig::default());
    session.act(OverviewSettingsAction::Show, &mut config, &mut None);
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

  fn inert(panel: &OverviewSettings, label: &str) -> Option<String> {
    panel
      .rows()
      .find(|row| row.label == label)
      .and_then(|row| row.inert.clone())
  }

  fn id_of(key: &str) -> OverviewSettingId {
    ids()
      .zip(SETTINGS)
      .find(|(_, setting)| setting.key == key)
      .map_or_else(|| panic!("no setting {key}"), |(id, _)| id)
  }

  #[test]
  fn every_option_is_one_its_setting_takes() {
    let overview = OverviewConfig::default();
    for setting in SETTINGS {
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
  }

  /// Each setting, stepped either way, saves into the files as the
  /// overview shows it, with no key the config ignores.
  #[test]
  fn every_step_saves_as_shown() {
    let files = vec![main_file(MAIN)];
    for id in ids() {
      for steps in [1, -1, 5] {
        let mut config = config_of(&files);
        let mut session = shown_session();
        session.act(
          OverviewSettingsAction::Step { id, steps },
          &mut config,
          &mut None,
        );

        let edits = session.changes(&config.value.overview, None);
        let edited =
          config_edit::edited_files(&files, &edits).expect("edits");
        let saved = config_of(&with_edited(&files, &edited));
        assert!(
          super::is_same(&saved.value.overview, &config.value.overview)
            .unwrap_or(false),
          "{id:?} by {steps}: {edits:?}"
        );
      }
    }
  }

  #[test]
  fn numbers_step_on_their_grid() {
    let grid = (8.0, 120.0, 4.0);
    let number = |value: Option<serde_json::Value>| {
      value.and_then(|value| value.as_f64())
    };

    assert_eq!(number(stepped_number(Some(30.0), 1, grid)), Some(32.0));
    assert_eq!(number(stepped_number(Some(30.0), -1, grid)), Some(28.0));
    assert_eq!(number(stepped_number(Some(32.0), 5, grid)), Some(52.0));
    assert_eq!(number(stepped_number(Some(10.0), -5, grid)), Some(8.0));
    assert_eq!(stepped_number(Some(120.0), 1, grid), None);
    assert_eq!(stepped_number(Some(8.0), -1, grid), None);
    assert_eq!(stepped_number(None, 1, grid), None);

    // As an `f32` field reads 0.35.
    let fraction = (0.0, 1.0, 0.05);
    let dim = f64::from(0.35_f32);
    assert_eq!(number(stepped_number(Some(dim), 1, fraction)), Some(0.4));
    assert_eq!(number(stepped_number(Some(dim), -1, fraction)), Some(0.3));

    assert_eq!(number_text(dim, 0.05), "0.35");
    assert_eq!(number_text(48.0, 4.0), "48");
    assert_eq!(number_text(0.0, 0.05), "0");
    assert_eq!(number_text(0.125, 0.05), "0.125");
  }

  #[test]
  fn choices_go_round() {
    let mut config = config_of(&[main_file(MAIN)]);
    let mut session = shown_session();
    let transition = id_of("transition");

    session.act(
      OverviewSettingsAction::Step {
        id: transition,
        steps: 1,
      },
      &mut config,
      &mut None,
    );
    assert_eq!(config.value.overview.transition, OverviewTransition::None);
    session.act(
      OverviewSettingsAction::Step {
        id: transition,
        steps: 1,
      },
      &mut config,
      &mut None,
    );
    assert_eq!(config.value.overview.transition, OverviewTransition::Zoom);
    session.act(
      OverviewSettingsAction::Step {
        id: transition,
        steps: -1,
      },
      &mut config,
      &mut None,
    );
    assert_eq!(config.value.overview.transition, OverviewTransition::None);
  }

  #[test]
  fn the_panel_lists_every_setting_and_marks_changes() {
    let mut config = config_of(&[main_file(MAIN)]);
    let mut session = shown_session();

    let shown = panel(&session, &config);
    let titles = shown
      .groups
      .iter()
      .map(|group| group.title.as_str())
      .collect::<Vec<_>>();
    assert_eq!(
      titles,
      ["Cards", "Exposé", "Motion", "Overview", "Search", "Look"]
    );
    assert_eq!(shown.row_count(), SETTINGS.len());
    assert_eq!(row_value(&shown, "margin"), ("32 px".to_string(), false));
    assert_eq!(row_value(&shown, "lean").0, "6\u{b0}");
    // The accent is the border color's until set.
    assert_eq!(row_value(&shown, "look.colors.accent").0, "border color");
    // A delay does nothing without a corner.
    assert!(inert(&shown, "hot_corner.delay_ms").is_some());
    // An order does nothing without a delay between cards.
    assert!(inert(&shown, "open.order").is_some());
    // Nor an exposé's settings while it is off.
    assert!(inert(&shown, "windows.expose.gap").is_some());
    assert_eq!(inert(&shown, "windows.expose.style"), None);
    assert_eq!(inert(&shown, "card_scale"), None);

    let margin = id_of("margin");
    let radius = id_of("look.corner_radius");
    session.act(
      OverviewSettingsAction::Step {
        id: margin,
        steps: 1,
      },
      &mut config,
      &mut None,
    );
    session.act(
      OverviewSettingsAction::Step {
        id: radius,
        steps: -5,
      },
      &mut config,
      &mut None,
    );
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "margin"), ("40 px".to_string(), true));
    assert_eq!(
      row_value(&shown, "look.corner_radius"),
      ("5 px".to_string(), true)
    );
    assert_eq!(shown.unsaved, 2);

    session.act(
      OverviewSettingsAction::Revert(margin),
      &mut config,
      &mut None,
    );
    let shown = panel(&session, &config);
    assert_eq!(row_value(&shown, "margin"), ("32 px".to_string(), false));
    assert_eq!(shown.unsaved, 1);

    session.act(OverviewSettingsAction::RevertAll, &mut config, &mut None);
    assert_eq!(panel(&session, &config).unsaved, 0);
    assert!(
      (config.value.overview.look.corner_radius - 10.0).abs() < 1e-6
    );

    session.act(OverviewSettingsAction::Close, &mut config, &mut None);
    assert!(session.panel(&config, &open()).is_none());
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
    let mut session = shown_session();

    for (key, steps) in [
      ("margin", 1),
      ("look.corner_radius", -2),
      ("hot_corner.delay_ms", 2),
    ] {
      session.act(
        OverviewSettingsAction::Step {
          id: id_of(key),
          steps,
        },
        &mut config,
        &mut None,
      );
    }
    session.act(OverviewSettingsAction::Save, &mut config, &mut None);
    let shown = panel(&session, &config);
    assert_eq!(
      shown.note.as_ref().map(|note| note.text.as_str()),
      Some("Saved to overview.yaml.")
    );
    assert_eq!(shown.unsaved, 0);

    // `hot_corner` is only commented in the sample, so it is added as a
    // block of its own; the rest change in place.
    let after = read(&overview_file);
    assert!(after.contains("delay_ms: 400"), "{after}");
    let changed = before
      .lines()
      .zip(after.lines())
      .filter(|(before, after)| before != after)
      .map(|(_, after)| after.trim())
      .take(2)
      .collect::<Vec<_>>();
    assert_eq!(changed, ["margin: 72", "corner_radius: 12"]);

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
      &mut None,
    );
    let changed = after.replace("lean: 6", "lean: 8");
    assert_ne!(changed, after);
    std::fs::write(&overview_file, changed).expect("a write");
    session.act(OverviewSettingsAction::Save, &mut config, &mut None);
    let note = panel(&session, &config).note.expect("a note");
    assert!(
      note.is_error && note.text.contains("reload"),
      "{}",
      note.text
    );
    assert!(read(&overview_file).contains("margin: 72"));

    let _ = std::fs::remove_dir_all(&folder);
  }

  #[test]
  fn the_panel_switches_presets_and_saves_into_the_one_shown() {
    let (folder, _) = sample_folder("presets");
    let overview_file = folder.join("overview.yaml");
    let mut contents = read(&overview_file);
    contents.push_str("  presets:\n    fast:\n      duration_ms: 200\n");
    std::fs::write(&overview_file, contents).expect("a write");
    let mut config =
      UserConfig::new(Some(folder.join("config.yaml"))).expect("a config");
    let margin = config.value.overview.margin;
    let mut session = shown_session();

    let mut preset = None;
    let switched = session.act(
      OverviewSettingsAction::Step {
        id: super::PRESET_ROW,
        steps: 1,
      },
      &mut config,
      &mut preset,
    );
    assert!(switched);
    assert_eq!(preset.as_deref(), Some("fast"));

    session.act(
      OverviewSettingsAction::Step {
        id: id_of("margin"),
        steps: 1,
      },
      &mut config,
      &mut preset,
    );
    // Not switched away from with changes unsaved.
    let mut other = preset.clone();
    session.act(
      OverviewSettingsAction::Step {
        id: super::PRESET_ROW,
        steps: 1,
      },
      &mut config,
      &mut other,
    );
    assert_eq!(other, preset);

    session.act(OverviewSettingsAction::Save, &mut config, &mut preset);
    let after = read(&overview_file);
    assert!(after.contains("      margin: 72"), "{after}");
    let reloaded =
      UserConfig::new(Some(folder.join("config.yaml"))).expect("a config");
    let overview = &reloaded.value.overview;
    assert!((overview.margin - margin).abs() < f32::EPSILON);
    assert!((overview.preset(Some("fast")).margin - 72.0).abs() < 1e-3);
    assert_eq!(overview.preset(Some("fast")).duration_ms, 200);

    let _ = std::fs::remove_dir_all(&folder);
  }
}
