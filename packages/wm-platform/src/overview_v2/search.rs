//! Matching windows against what is typed in the overview.

use std::collections::HashSet;

use crate::{OverviewScreen, OverviewWindow};

/// What a query matches across every screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Matches {
  /// Windows matching it.
  pub windows: HashSet<isize>,

  /// The best match: a screen's index, its workspace and its window, or
  /// no window for a workspace matched by name alone.
  pub best: Option<(usize, String, Option<isize>)>,
}

/// What `query` matches among `screens`' windows, by title and process
/// name, and their workspaces, by name. Windows of `first_screen` win
/// ties.
pub(super) fn search(
  query: &str,
  screens: &[OverviewScreen],
  first_screen: usize,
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
      for window in workspace.windows.iter().filter(|w| !w.is_hidden_tab) {
        let Some(score) = window_score(&terms, window) else {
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
        && terms.iter().all(|term| {
          text_score(term, &workspace.label.to_lowercase()).is_some()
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

/// How well `window` matches every one of `terms`; `None` if any misses.
fn window_score(terms: &[String], window: &OverviewWindow) -> Option<u32> {
  let title = window.title.to_lowercase();
  let process = window.process_name.to_lowercase();
  terms.iter().try_fold(0, |total, term| {
    let score = text_score(term, &title)
      .into_iter()
      .chain(text_score(term, &process))
      .max()?;
    Some(total + score)
  })
}

/// How well `term` matches `text`: 3 at its start, 2 at a word's start, 1
/// anywhere else; `None` if not at all.
fn text_score(term: &str, text: &str) -> Option<u32> {
  if text.starts_with(term) {
    return Some(3);
  }
  let at_word = text
    .match_indices(term)
    .any(|(at, _)| text[..at].ends_with(|c: char| !c.is_alphanumeric()));
  if at_word {
    return Some(2);
  }
  text.contains(term).then_some(1)
}

#[cfg(test)]
mod tests {
  use super::search;
  use crate::{
    OverviewOnScreen, OverviewScreen, OverviewWindow, OverviewWorkspace,
    Rect,
  };

  fn window(hwnd: isize, title: &str, process: &str) -> OverviewWindow {
    OverviewWindow {
      hwnd,
      title: title.to_string(),
      process_name: process.to_string(),
      rect: Rect::from_xy(0, 0, 100, 100),
      is_tiling: true,
      is_minimized: false,
      is_hidden_tab: false,
      on_screen: OverviewOnScreen::default(),
      opacity: 255,
      overlays: Vec::new(),
      border: None,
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
}
