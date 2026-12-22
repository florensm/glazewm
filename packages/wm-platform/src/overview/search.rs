//! Matching windows against what is typed in the overview.

use std::collections::HashSet;

use crate::{
  overview::style::{
    OverviewCardWindows, OverviewMinimizedWindows, OverviewSearch,
    OverviewSearchField,
  },
  OverviewScreen, OverviewWindow,
};

/// What a query matches across every screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Matches {
  /// Windows matching it.
  pub windows: HashSet<isize>,

  /// The best match: a screen's index, its workspace and its window, or
  /// no window for a workspace matched by name alone.
  pub best: Option<(usize, String, Option<isize>)>,
}

/// What a query found, as the search box tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
  Windows(usize),

  /// No window, but the workspace of this name.
  Workspace(String),
  Nothing,
}

impl Matches {
  pub fn found(&self) -> Found {
    match &self.best {
      _ if !self.windows.is_empty() => Found::Windows(self.windows.len()),
      Some((_, workspace, _)) => Found::Workspace(workspace.clone()),
      None => Found::Nothing,
    }
  }
}

impl std::fmt::Display for Found {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Windows(1) => write!(f, "1 window"),
      Self::Windows(count) => write!(f, "{count} windows"),
      Self::Workspace(name) => write!(f, "Workspace {name}"),
      Self::Nothing => write!(f, "No matches"),
    }
  }
}

/// What `query` matches among `screens`' windows, by title and process
/// name, and their workspaces, by name, as far as `how` looks; minimized
/// windows and stacks' hidden tabs as far as `shown` shows them. Windows
/// of `first_screen` win ties.
pub(super) fn search(
  query: &str,
  screens: &[OverviewScreen],
  first_screen: usize,
  how: &OverviewSearch,
  shown: &OverviewCardWindows,
) -> Matches {
  let terms = terms(query);
  let mut matches = Matches::default();
  if terms.is_empty() {
    return matches;
  }

  // Screens from `first_screen` on, then the rest.
  let order = (first_screen..screens.len()).chain(0..first_screen);
  let mut best_score = 0;
  let mut best_name = None;
  for index in order {
    let Some(screen) = screens.get(index) else {
      continue;
    };
    for workspace in &screen.workspaces {
      let searched = workspace.windows.iter().filter(|window| {
        if window.is_minimized {
          return !window.is_hidden_tab
            && shown.minimized != OverviewMinimizedWindows::Hidden;
        }
        !window.is_hidden_tab || shown.expose.shows_tabs()
      });
      for window in searched {
        let Some(score) = window_score(&terms, window, how) else {
          continue;
        };
        matches.windows.insert(window.hwnd);
        if score > best_score {
          best_score = score;
          matches.best =
            Some((index, workspace.name.clone(), Some(window.hwnd)));
        }
      }
      if best_name.is_none()
        && how.looks_in(OverviewSearchField::Workspace)
        && terms.iter().all(|term| {
          text_score(term, &workspace.label.to_lowercase(), how.fuzzy)
            .is_some()
        })
      {
        best_name = Some((index, workspace.name.clone(), None));
      }
    }
  }

  if matches.best.is_none() {
    matches.best = best_name;
  }
  matches
}

/// The query's words, in lower case.
fn terms(query: &str) -> Vec<String> {
  query.split_whitespace().map(str::to_lowercase).collect()
}

/// How well `window` matches every one of `terms` in the fields `how`
/// looks through; `None` if any misses.
fn window_score(
  terms: &[String],
  window: &OverviewWindow,
  how: &OverviewSearch,
) -> Option<u32> {
  let fields = [
    (OverviewSearchField::Title, &window.title),
    (OverviewSearchField::App, &window.process_name),
  ]
  .into_iter()
  .filter(|(field, _)| how.looks_in(*field))
  .map(|(_, text)| text.to_lowercase())
  .collect::<Vec<_>>();
  terms.iter().try_fold(0, |total, term| {
    let score = fields
      .iter()
      .filter_map(|text| text_score(term, text, how.fuzzy))
      .max()?;
    Some(total + score)
  })
}

/// How well `term` matches `text`: 4 at its start, 3 at a word's start, 2
/// anywhere else, and with `fuzzy`, 1 for its letters in order with
/// others between; `None` if not at all.
fn text_score(term: &str, text: &str, fuzzy: bool) -> Option<u32> {
  if text.starts_with(term) {
    return Some(4);
  }
  let at_word = text
    .match_indices(term)
    .any(|(at, _)| text[..at].ends_with(|c: char| !c.is_alphanumeric()));
  if at_word {
    return Some(3);
  }
  if text.contains(term) {
    return Some(2);
  }
  (fuzzy && is_subsequence(term, text)).then_some(1)
}

/// Whether `term`'s characters all appear in `text`, in order.
fn is_subsequence(term: &str, text: &str) -> bool {
  let mut chars = text.chars();
  term.chars().all(|wanted| chars.any(|c| c == wanted))
}

#[cfg(test)]
mod tests {
  use super::Found;
  use crate::{
    overview::style::{
      OverviewCardWindows, OverviewExpose, OverviewExposeStyle,
      OverviewMinimizedWindows, OverviewSearch, OverviewSearchField,
    },
    OverviewScreen, OverviewWindow, OverviewWorkspace, Rect,
  };

  fn search(
    query: &str,
    screens: &[OverviewScreen],
    first: usize,
  ) -> super::Matches {
    super::search(
      query,
      screens,
      first,
      &OverviewSearch::default(),
      &OverviewCardWindows::default(),
    )
  }

  fn search_with(
    query: &str,
    screens: &[OverviewScreen],
    how: &OverviewSearch,
  ) -> super::Matches {
    super::search(query, screens, 0, how, &OverviewCardWindows::default())
  }

  fn window(hwnd: isize, title: &str, process: &str) -> OverviewWindow {
    OverviewWindow {
      hwnd,
      title: title.to_string(),
      process_name: process.to_string(),
      rect: Rect::from_xy(0, 0, 100, 100),
      is_minimized: false,
      is_hidden_tab: false,
      opacity: 255,
      border: None,
      selected_border: None,
      corner_radius: 0.0,
    }
  }

  fn screen(
    workspaces: Vec<(&str, Vec<OverviewWindow>)>,
  ) -> OverviewScreen {
    OverviewScreen {
      workspaces: workspaces
        .into_iter()
        .map(|(name, windows)| OverviewWorkspace {
          name: name.to_string(),
          label: name.to_string(),
          windows,
          ..OverviewWorkspace::default()
        })
        .collect(),
      ..OverviewScreen::default()
    }
  }

  #[test]
  fn every_word_must_match_title_or_process() {
    let screens = [screen(vec![(
      "1",
      vec![
        window(1, "Inbox - Mail", "outlook.exe"),
        window(2, "Release notes", "code.exe"),
      ],
    )])];
    let matches = search("mail out", &screens, 0);
    assert_eq!(matches.windows.len(), 1);
    assert!(matches.windows.contains(&1));
    assert_eq!(matches.best, Some((0, "1".into(), Some(1))));
    assert!(search("mail zzz", &screens, 0).windows.is_empty());
  }

  #[test]
  fn starts_of_words_beat_the_middle_and_ties_keep_the_first() {
    let screens = [
      screen(vec![("1", vec![window(1, "Sidecar", "a.exe")])]),
      screen(vec![("2", vec![window(2, "Car rental", "b.exe")])]),
      screen(vec![("3", vec![window(3, "Car wash", "c.exe")])]),
    ];
    assert_eq!(
      search("car", &screens, 0).best,
      Some((1, "2".into(), Some(2)))
    );
    // From the third screen on, its window comes first.
    assert_eq!(
      search("car", &screens, 2).best,
      Some((2, "3".into(), Some(3)))
    );
  }

  #[test]
  fn a_workspace_matches_by_name_when_no_window_does() {
    let screens = [screen(vec![("web", vec![]), ("music", vec![])])];
    let matches = search("mus", &screens, 0);
    assert!(matches.windows.is_empty());
    assert_eq!(matches.best, Some((0, "music".into(), None)));
    assert_eq!(search("  ", &screens, 0), super::Matches::default());
  }

  #[test]
  fn only_the_chosen_fields_are_looked_through() {
    let screens = [screen(vec![(
      "mail",
      vec![window(1, "Inbox", "outlook.exe")],
    )])];
    let titles = OverviewSearch {
      fields: vec![OverviewSearchField::Title],
      ..OverviewSearch::default()
    };
    assert!(search_with("outlook", &screens, &titles).windows.is_empty());
    assert_eq!(search_with("mail", &screens, &titles).best, None);
    assert!(search_with("inbox", &screens, &titles).windows.contains(&1));
  }

  #[test]
  fn fuzzy_matches_letters_in_order_below_plain_matches() {
    let screens = [screen(vec![(
      "1",
      vec![
        window(1, "Visual Studio Code", "code.exe"),
        window(2, "vscode notes", "notepad.exe"),
      ],
    )])];
    assert_eq!(search("vsc", &screens, 0).windows.len(), 1);
    let fuzzy = OverviewSearch {
      fuzzy: true,
      ..OverviewSearch::default()
    };
    let matches = search_with("vsc", &screens, &fuzzy);
    assert_eq!(matches.windows.len(), 2);
    assert_eq!(matches.best, Some((0, "1".into(), Some(2))));
  }

  #[test]
  fn minimized_windows_are_found_unless_hidden() {
    let mut minimized = window(2, "Mail", "outlook.exe");
    minimized.is_minimized = true;
    let screens = [screen(vec![(
      "1",
      vec![window(1, "Notes", "notepad.exe"), minimized],
    )])];
    let matches = search("mail", &screens, 0);
    assert!(matches.windows.contains(&2));
    assert_eq!(matches.best, Some((0, "1".into(), Some(2))));

    let hidden = super::search(
      "mail",
      &screens,
      0,
      &OverviewSearch::default(),
      &OverviewCardWindows {
        minimized: OverviewMinimizedWindows::Hidden,
        ..OverviewCardWindows::default()
      },
    );
    assert!(hidden.windows.is_empty());
    assert_eq!(hidden.best, None);
  }

  #[test]
  fn what_is_found_is_told_apart_from_nothing() {
    let screens = [screen(vec![
      ("web", vec![window(1, "News", "firefox.exe")]),
      ("mail", vec![]),
    ])];
    let found = |query| search(query, &screens, 0).found();
    assert_eq!(found("news"), Found::Windows(1));
    assert_eq!(found("mail"), Found::Workspace("mail".to_string()));
    assert_eq!(found("nowhere"), Found::Nothing);
    assert_eq!(Found::Windows(1).to_string(), "1 window");
    assert_eq!(Found::Windows(2).to_string(), "2 windows");
  }

  #[test]
  fn hidden_tabs_are_found_only_where_an_expose_shows_them() {
    let mut tab = window(2, "Mail", "outlook.exe");
    tab.is_hidden_tab = true;
    let screens = [screen(vec![("1", vec![tab])])];
    assert!(search("mail", &screens, 0).windows.is_empty());

    let expose = |stack_tabs| OverviewCardWindows {
      expose: OverviewExpose {
        style: OverviewExposeStyle::Grid,
        stack_tabs,
        ..OverviewExpose::default()
      },
      ..OverviewCardWindows::default()
    };
    let found = |shown: &OverviewCardWindows| {
      super::search("mail", &screens, 0, &OverviewSearch::default(), shown)
        .windows
        .len()
    };
    assert_eq!(found(&expose(true)), 1);
    assert_eq!(found(&expose(false)), 0);
  }
}
