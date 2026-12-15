//! Writes settings into the config files as they are written: only the
//! line of each setting changes, or new lines go where it belongs, so the
//! files keep their comments, order and layout.
//!
//! Reads YAML's block style, which the sample config is written in. A
//! setting inside a mapping written on one line (`look: { a: 1 }`) is
//! refused rather than the line rewritten.

use std::{fs, path::Path};

use anyhow::{bail, Context};

use crate::config_files::ConfigFile;

/// A setting to write: its keys from the top of the config, and its value
/// as YAML, e.g. `48`, `"spread"` or `["sparks", "dust"]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingEdit {
  pub keys: Vec<String>,
  pub value: String,
}

impl SettingEdit {
  /// Its keys joined with dots, as the config's errors name settings.
  pub fn dotted(&self) -> String {
    self.keys.join(".")
  }
}

/// `files` with `edits` written into them, the main file first: each edit
/// into the file that already has the most of its keys, or the main one
/// if none has any. Returns only the files that changed.
pub fn edited_files(
  files: &[ConfigFile],
  edits: &[SettingEdit],
) -> anyhow::Result<Vec<ConfigFile>> {
  let mut documents = files
    .iter()
    .map(|file| Document::parse(&file.contents))
    .collect::<Vec<_>>();
  let mut is_changed = vec![false; files.len()];

  for edit in edits {
    if edit.keys.is_empty() {
      bail!("A setting to write has no keys.");
    }

    // Ties go to the earlier file, the main one first.
    let index = documents
      .iter()
      .enumerate()
      .max_by_key(|(index, document)| {
        (document.depth_of(&edit.keys), std::cmp::Reverse(*index))
      })
      .map_or(0, |(index, _)| index);

    let Some(document) = documents.get_mut(index) else {
      bail!("No config file to write `{}` into.", edit.dotted());
    };
    document.set(&edit.keys, &edit.value).with_context(|| {
      format!(
        "Unable to write `{}` into {}.",
        edit.dotted(),
        files[index].path.display()
      )
    })?;
    is_changed[index] = true;
  }

  Ok(
    files
      .iter()
      .zip(documents)
      .zip(is_changed)
      .filter(|(_, is_changed)| *is_changed)
      .map(|((file, document), _)| ConfigFile {
        path: file.path.clone(),
        contents: document.to_string(),
      })
      .collect(),
  )
}

/// Replaces the file at `file.path` with `file.contents`: written beside
/// it first, then moved over it, so a failed write leaves it whole. A
/// linked file is written where it links to.
pub fn write_file(file: &ConfigFile) -> anyhow::Result<()> {
  let target =
    fs::canonicalize(&file.path).unwrap_or_else(|_| file.path.clone());
  let name = target
    .file_name()
    .with_context(|| format!("{} isn't a file.", target.display()))?;
  let mut temp_name = name.to_os_string();
  temp_name.push(".glazewm-tmp");
  let temp = target.with_file_name(temp_name);

  fs::write(&temp, &file.contents)
    .with_context(|| format!("Unable to write {}.", temp.display()))?;
  if let Err(err) = fs::rename(&temp, &target) {
    let _ = fs::remove_file(&temp);
    return Err(err).with_context(|| {
      format!("Unable to replace {}.", target.display())
    });
  }
  Ok(())
}

/// Whether `path` names a file the config can be written into.
pub fn is_writable(path: &Path) -> bool {
  fs::metadata(path)
    .is_ok_and(|metadata| !metadata.permissions().readonly())
}

/// A YAML file as lines, with what to put back around them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Document {
  lines: Vec<String>,

  /// `"\r\n"` if the file's lines end so, else `"\n"`.
  ending: &'static str,

  ends_with_newline: bool,
  has_bom: bool,
}

/// What a line holds, as far as the editor reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
  /// Blank, a comment, or a document marker: nothing structural.
  Empty,

  /// `key: value`, the value without its comment; empty when a block
  /// follows on the lines below.
  Key {
    indent: usize,
    key: String,
    value: String,
  },

  /// Anything else, e.g. a list item or a scalar's continuation.
  Other { indent: usize },
}

impl Line {
  fn parse(line: &str) -> Self {
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();

    if trimmed.trim().is_empty()
      || trimmed.starts_with('#')
      || (indent == 0 && (trimmed.starts_with("---") || trimmed == "..."))
    {
      return Self::Empty;
    }

    match split_key(trimmed) {
      Some((key, rest)) => Self::Key {
        indent,
        key,
        value: split_value(rest).0.to_string(),
      },
      None => Self::Other { indent },
    }
  }

  fn indent(&self) -> Option<usize> {
    match self {
      Self::Empty => None,
      Self::Key { indent, .. } | Self::Other { indent } => Some(*indent),
    }
  }
}

/// Lines `start..end` of a mapping's entries, under a key indented by
/// `parent_indent`, or at the top without one.
#[derive(Clone, Copy, Debug)]
struct Scope {
  start: usize,
  end: usize,
  parent_indent: Option<usize>,
}

impl Document {
  fn parse(contents: &str) -> Self {
    let (has_bom, contents) = match contents.strip_prefix('\u{feff}') {
      Some(rest) => (true, rest),
      None => (false, contents),
    };
    let ending = if contents.contains("\r\n") {
      "\r\n"
    } else {
      "\n"
    };
    let ends_with_newline = contents.ends_with('\n');
    let body = contents.strip_suffix('\n').unwrap_or(contents);
    let lines = if body.is_empty() && !ends_with_newline {
      Vec::new()
    } else {
      body
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
    };

    Self {
      lines,
      ending,
      ends_with_newline,
      has_bom,
    }
  }

  fn line(&self, index: usize) -> Line {
    Line::parse(&self.lines[index])
  }

  fn top(&self) -> Scope {
    Scope {
      start: 0,
      end: self.lines.len(),
      parent_indent: None,
    }
  }

  /// Line of the entry `key` directly in `scope`, if it has one.
  fn find(&self, scope: Scope, key: &str) -> Option<usize> {
    let indent = self.child_indent(scope)?;
    (scope.start..scope.end).find(|&index| {
      matches!(
        self.line(index),
        Line::Key { indent: i, key: k, .. } if i == indent && k == key
      )
    })
  }

  /// Indent of the entries directly in `scope`, if it has any.
  fn child_indent(&self, scope: Scope) -> Option<usize> {
    (scope.start..scope.end).find_map(|index| self.line(index).indent())
  }

  /// Lines of what is nested under the key on line `index`.
  fn children(&self, index: usize) -> Scope {
    let indent = self.line(index).indent().unwrap_or(0);
    let end = (index + 1..self.lines.len())
      .find(|&i| self.line(i).indent().is_some_and(|i| i <= indent))
      .unwrap_or(self.lines.len());

    Scope {
      start: index + 1,
      end,
      parent_indent: Some(indent),
    }
  }

  /// One past the last line of `scope` that isn't blank or a comment, or
  /// its start without one: comments after it, e.g. settings commented
  /// out, stay after what is added.
  fn content_end(&self, scope: Scope) -> usize {
    (scope.start..scope.end)
      .rev()
      .find(|&index| self.line(index).indent().is_some())
      .map_or(scope.start, |index| index + 1)
  }

  /// How many of `keys`, from the first, the file has as nested entries.
  fn depth_of(&self, keys: &[String]) -> usize {
    let mut scope = self.top();
    for (depth, key) in keys.iter().enumerate() {
      let Some(index) = self.find(scope, key) else {
        return depth;
      };
      scope = self.children(index);
    }
    keys.len()
  }

  /// Indent each level adds: the least seen in the file, else 2.
  fn indent_unit(&self) -> usize {
    (0..self.lines.len())
      .filter_map(|index| {
        let Line::Key { indent, value, .. } = self.line(index) else {
          return None;
        };
        if !value.is_empty() {
          return None;
        }
        let child = self.child_indent(self.children(index))?;
        child.checked_sub(indent).filter(|unit| *unit > 0)
      })
      .min()
      .unwrap_or(2)
  }

  /// Sets the entry at `keys` to `value`, adding it and any missing
  /// mappings above it.
  fn set(&mut self, keys: &[String], value: &str) -> anyhow::Result<()> {
    let mut scope = self.top();

    for (depth, key) in keys.iter().enumerate() {
      let Some(index) = self.find(scope, key) else {
        self.insert(scope, &keys[depth..], value);
        return Ok(());
      };

      let Line::Key { value: written, .. } = self.line(index) else {
        unreachable!("`find` returns key lines only");
      };
      let is_block = written.is_empty() || is_block_scalar(&written);

      if depth + 1 == keys.len() {
        self.replace(index, is_block, value);
        return Ok(());
      }
      if !is_block {
        bail!(
          "`{}` is written on one line ({written}); set `{}: {value}` \
           in it by hand.",
          keys[..=depth].join("."),
          keys[depth + 1..].join(".")
        );
      }
      scope = self.children(index);
    }

    Ok(())
  }

  /// Gives the key on line `index` `value`, dropping the block that held
  /// its value before if `is_block`.
  fn replace(&mut self, index: usize, is_block: bool, value: &str) {
    if is_block {
      let end = self.content_end(self.children(index));
      self.lines.drain(index + 1..end);
    }

    let line = &self.lines[index];
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();
    let Some((_, rest)) = split_key(trimmed) else {
      return;
    };
    let (_, comment) = split_value(rest);
    let key_end = line.len() - rest.len();
    let key_part = line[indent..key_end].trim_end();

    self.lines[index] =
      format!("{}{key_part} {value}{comment}", " ".repeat(indent));
  }

  /// Adds `keys` nested in one another at the end of `scope`, the last
  /// set to `value`.
  fn insert(&mut self, scope: Scope, keys: &[String], value: &str) {
    let unit = self.indent_unit();
    let indent = self.child_indent(scope).unwrap_or_else(|| {
      scope.parent_indent.map_or(0, |parent| parent + unit)
    });

    let new_lines = keys.iter().enumerate().map(|(depth, key)| {
      let pad = " ".repeat(indent + depth * unit);
      if depth + 1 == keys.len() {
        format!("{pad}{}: {value}", yaml_key(key))
      } else {
        format!("{pad}{}:", yaml_key(key))
      }
    });

    // A new section goes at the end of the file, after a blank line.
    let at = if scope.parent_indent.is_none() {
      while self.lines.last().is_some_and(|line| line.trim().is_empty()) {
        self.lines.pop();
      }
      if !self.lines.is_empty() {
        self.lines.push(String::new());
      }
      self.lines.len()
    } else {
      self.content_end(scope)
    };

    let new_lines = new_lines.collect::<Vec<_>>();
    self.lines.splice(at..at, new_lines);
    self.ends_with_newline = true;
  }
}

impl std::fmt::Display for Document {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    if self.has_bom {
      f.write_str("\u{feff}")?;
    }
    f.write_str(&self.lines.join(self.ending))?;
    if self.ends_with_newline && !self.lines.is_empty() {
      f.write_str(self.ending)?;
    }
    Ok(())
  }
}

/// The key of a `key: value` line, unquoted, and what follows its colon.
/// `None` for a line that isn't one, e.g. a list item.
fn split_key(line: &str) -> Option<(String, &str)> {
  let first = line.chars().next()?;
  if matches!(first, '-' | '?' | '{' | '[' | '&' | '*' | '!' | '|' | '>') {
    return None;
  }

  let (key, after) = if first == '"' || first == '\'' {
    let end = quoted_end(line)?;
    (unquote(&line[..end]), line[end..].trim_start_matches(' '))
  } else {
    let colon = line.char_indices().find_map(|(index, c)| {
      let next = line[index + c.len_utf8()..].chars().next();
      (c == ':' && next.is_none_or(char::is_whitespace)).then_some(index)
    })?;
    let key = &line[..colon];
    if key.contains(" #") {
      return None;
    }
    (key.trim_end().to_string(), &line[colon..])
  };

  let rest = after.strip_prefix(':')?;
  (rest.is_empty() || rest.starts_with([' ', '\t']))
    .then(|| (key, rest.trim_start_matches([' ', '\t'])))
}

/// A value as written after a key's colon, and what follows it: its
/// comment with the space before it, or nothing.
fn split_value(rest: &str) -> (&str, &str) {
  if rest.is_empty() || rest.starts_with('#') {
    return ("", rest);
  }

  let value_end = if rest.starts_with(['"', '\'']) {
    quoted_end(rest).unwrap_or(rest.len())
  } else {
    rest
      .char_indices()
      .find(|&(index, c)| c == '#' && rest[..index].ends_with([' ', '\t']))
      .map_or(rest.len(), |(index, _)| index)
  };

  let value = rest[..value_end].trim_end();
  let tail = &rest[value.len()..];
  // Only a comment is kept after the value.
  let comment = if tail.trim_start().starts_with('#') {
    tail
  } else {
    ""
  };
  (value, comment)
}

/// End of the quoted string `text` starts with, past its closing quote.
fn quoted_end(text: &str) -> Option<usize> {
  let quote = text.chars().next()?;
  let mut chars = text.char_indices().skip(1).peekable();

  while let Some((index, c)) = chars.next() {
    match c {
      '\\' if quote == '"' => {
        chars.next();
      }
      // `''` is a quote inside a single-quoted string.
      '\''
        if quote == '\''
          && chars.peek().is_some_and(|(_, c)| *c == '\'') =>
      {
        chars.next();
      }
      c if c == quote => return Some(index + 1),
      _ => {}
    }
  }
  None
}

/// The text of a quoted key.
fn unquote(quoted: &str) -> String {
  let inner = &quoted[1..quoted.len() - 1];
  if quoted.starts_with('\'') {
    inner.replace("''", "'")
  } else {
    inner.replace("\\\"", "\"").replace("\\\\", "\\")
  }
}

/// `key` as written in a config: bare if it can be, else quoted.
fn yaml_key(key: &str) -> String {
  let is_bare = !key.is_empty()
    && key
      .chars()
      .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    && !key.starts_with('-');

  if is_bare {
    key.to_string()
  } else {
    format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""))
  }
}

/// Whether `value` starts a block scalar, whose text is on the lines
/// below.
fn is_block_scalar(value: &str) -> bool {
  value.starts_with(['|', '>'])
}

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use super::*;

  fn edit(keys: &str, value: &str) -> SettingEdit {
    SettingEdit {
      keys: keys.split('.').map(str::to_string).collect(),
      value: value.to_string(),
    }
  }

  /// `contents` with `value` written at `keys`.
  fn set(contents: &str, keys: &str, value: &str) -> String {
    let mut document = Document::parse(contents);
    document
      .set(&edit(keys, value).keys, value)
      .expect("a writable setting");
    document.to_string()
  }

  #[test]
  fn changes_only_the_value_keeping_its_comment() {
    let contents = "\
# Overview.
overview:
  look:
    # Rounding.
    corner_radius: 14   # pixels
    font_family: \"Segoe UI\"
";
    assert_eq!(
      set(contents, "overview.look.corner_radius", "0"),
      contents.replace("corner_radius: 14", "corner_radius: 0")
    );
    assert_eq!(
      set(contents, "overview.look.font_family", "\"Consolas\""),
      contents.replace("\"Segoe UI\"", "\"Consolas\"")
    );
  }

  #[test]
  fn finds_keys_by_nesting_not_by_name() {
    let contents = "\
overview:
  layouts:
    expose:
      margin: 32
    stack:
      margin: 48
  margin: 1
";
    let written = set(contents, "overview.layouts.stack.margin", "64");
    assert!(written.contains("    stack:\n      margin: 64\n"));
    assert!(written.contains("    expose:\n      margin: 32\n"));
    assert!(written.contains("  margin: 1\n"));
  }

  #[test]
  fn adds_a_missing_key_after_its_siblings_before_trailing_comments() {
    let contents = "\
overview:
  look:
    corner_radius: 14
    # colors:
    #   accent: \"accent\"

  wallpaper:
    style: \"framed\"
";
    assert_eq!(
      set(contents, "overview.look.colors.accent", "\"accent\""),
      "\
overview:
  look:
    corner_radius: 14
    colors:
      accent: \"accent\"
    # colors:
    #   accent: \"accent\"

  wallpaper:
    style: \"framed\"
"
    );
  }

  #[test]
  fn adds_a_missing_section_at_the_end_of_the_file() {
    let contents = "general:\n  focus_follows_cursor: true\n\n\n";
    assert_eq!(
      set(contents, "overview.effects.glow", "true"),
      "\
general:
  focus_follows_cursor: true

overview:
  effects:
    glow: true
"
    );
    assert_eq!(
      set("", "overview.search_hint", "true"),
      "overview:\n  search_hint: true\n"
    );
  }

  #[test]
  fn takes_the_files_indent() {
    let contents = "overview:\n    look:\n        corner_radius: 14\n";
    assert_eq!(
      set(contents, "overview.wallpaper.padding", "8"),
      "\
overview:
    look:
        corner_radius: 14
    wallpaper:
        padding: 8
"
    );
  }

  #[test]
  fn fills_a_key_without_a_value() {
    let contents =
      "overview:\n  layouts:\n    grid:\n  layout: \"grid\"\n";
    assert_eq!(
      set(contents, "overview.layouts.grid.windows", "\"normal\""),
      "\
overview:
  layouts:
    grid:
      windows: \"normal\"
  layout: \"grid\"
"
    );
  }

  #[test]
  fn replaces_a_block_value_with_one_on_the_line() {
    let contents = "\
overview:
  effects:
    drop_particles:
      - \"confetti\"
      # Shiny.
      - \"glints\"
    # Wobbles.
    jelly: true
";
    assert_eq!(
      set(contents, "overview.effects.drop_particles", "\"none\""),
      "\
overview:
  effects:
    drop_particles: \"none\"
    # Wobbles.
    jelly: true
"
    );
  }

  #[test]
  fn reads_quoted_keys_and_quotes_new_ones() {
    let contents =
      "overview:\n  layouts:\n    \"my layout\":\n      zoom: 0.5\n";
    let written = set(contents, "overview.layouts.my layout.zoom", "0.7");
    assert!(written.contains("    \"my layout\":\n      zoom: 0.7\n"));

    let written = set(contents, "overview.layouts.a: b.zoom", "0.7");
    assert!(written.contains("    \"a: b\":\n      zoom: 0.7\n"));
  }

  #[test]
  fn keeps_line_endings_and_bom() {
    let contents = "\u{feff}overview:\r\n  search_hint: false\r\n";
    assert_eq!(
      set(contents, "overview.search_hint", "true"),
      "\u{feff}overview:\r\n  search_hint: true\r\n"
    );
  }

  #[test]
  fn keeps_hashes_inside_quotes() {
    let contents = "overview:\n  look:\n    colors:\n      card: \"#1c1c20e6\" # dark\n";
    assert_eq!(
      set(contents, "overview.look.colors.card", "\"#000000ff\""),
      "overview:\n  look:\n    colors:\n      card: \"#000000ff\" # dark\n"
    );
  }

  #[test]
  fn refuses_a_mapping_written_on_one_line() {
    let mut document =
      Document::parse("overview:\n  look: { corner_radius: 4 }\n");
    let err = document
      .set(&edit("overview.look.corner_radius", "0").keys, "0")
      .expect_err("an inline mapping");
    assert!(err
      .to_string()
      .contains("`overview.look` is written on one line"));
  }

  #[test]
  fn writes_into_the_file_with_the_most_of_the_keys() {
    let file = |name: &str, contents: &str| ConfigFile {
      path: PathBuf::from(name),
      contents: contents.to_string(),
    };
    let files = [
      file(
        "config.yaml",
        "include:\n  - \"overview.yaml\"\ngeneral:\n  x: 1\n",
      ),
      file(
        "overview.yaml",
        "overview:\n  layouts:\n    expose:\n      margin: 32\n",
      ),
    ];

    let edited = edited_files(
      &files,
      &[
        edit("overview.layouts.expose.window_gap", "12"),
        edit("overview.search_hint", "true"),
      ],
    )
    .expect("writable settings");

    assert_eq!(edited.len(), 1);
    assert_eq!(edited[0].path, PathBuf::from("overview.yaml"));
    assert_eq!(
      edited[0].contents,
      "\
overview:
  layouts:
    expose:
      margin: 32
      window_gap: 12
  search_hint: true
"
    );

    // Without any of its keys anywhere, the main file takes it.
    let edited = edited_files(&files[1..], &[edit("general.x", "2")])
      .expect("a writable setting");
    assert_eq!(edited[0].path, PathBuf::from("overview.yaml"));
    let edited = edited_files(&files, &[edit("animations.y", "2")])
      .expect("a writable setting");
    assert_eq!(edited[0].path, PathBuf::from("config.yaml"));
  }
}
