//! What a screen times its animations by, and how many cards it draws
//! and thumbnails it registers a frame.

use std::{
  collections::VecDeque,
  time::{Duration, Instant},
};

/// When the frame being drawn shows, which the zoom and the entrance are
/// timed by: the vblank estimate while animating, so they advance evenly
/// however late each wake-up is.
#[derive(Clone, Copy, Debug)]
pub(super) struct FrameTime(Instant);

impl FrameTime {
  pub fn new(at: Instant) -> Self {
    Self(at)
  }

  /// Moves on to the frame shown at `now`; never back, as a vblank
  /// estimate can be a little before a time read off the clock.
  pub fn advance(&mut self, now: Instant) {
    self.0 = self.0.max(now);
  }

  /// Starts something at `now`, e.g. a zoom on input. Returns when it
  /// started: `now` rather than the last frame's time, which is stale
  /// while nothing moved, and would have it seem long under way.
  pub fn start(&mut self, now: Instant) -> Instant {
    self.advance(now);
    now
  }

  /// Milliseconds from `started` to the frame being drawn.
  pub fn since(&self, started: Instant) -> f32 {
    self.0.saturating_duration_since(started).as_secs_f32() * 1000.0
  }
}

/// Most cards drawn in full in a frame, unless forced: each is a large
/// software drawing.
pub(super) const CARD_DRAWS_PER_FRAME: usize = 2;

/// Order to draw `count` cards in: `selected` first, as the one most
/// looked at, then those after it, then those before.
pub(super) fn draw_order(
  count: usize,
  selected: usize,
) -> impl Iterator<Item = usize> {
  let selected = selected.min(count.saturating_sub(1));
  (selected..count).chain(0..selected)
}

/// The cards a frame may still draw in full.
#[derive(Debug)]
pub(super) struct DrawBudget {
  left: Option<usize>,
  is_behind: bool,
}

impl DrawBudget {
  /// `CARD_DRAWS_PER_FRAME` draws, or any number when `force`.
  pub fn new(force: bool) -> Self {
    Self {
      left: (!force).then_some(CARD_DRAWS_PER_FRAME),
      is_behind: false,
    }
  }

  /// Takes a draw. Returns whether one was left; if not, the card waits
  /// for a later frame.
  pub fn take(&mut self) -> bool {
    match &mut self.left {
      None => true,
      Some(0) => {
        self.is_behind = true;
        false
      }
      Some(left) => {
        *left -= 1;
        true
      }
    }
  }

  /// Whether a card was left to draw on a later frame.
  pub fn is_behind(&self) -> bool {
    self.is_behind
  }
}

/// Longest a frame spends registering what an open left for later. Each
/// registration is a round trip to the composition thread; at least one
/// step is taken a frame, however long it takes.
pub(super) const REGISTRATION_BUDGET: Duration = Duration::from_millis(2);

/// A step of registering a screen's thumbnails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Registration {
  /// Window `window` of scene `scene`, with its overlays.
  SceneWindow { scene: usize, window: usize },
  /// The scenes' drawn borders and badges.
  SceneMarks,
  /// Card `index`'s tab bars, previews and picture.
  Card(usize),
  /// What shows over the cards: effects, highlights, the search line, the
  /// sheet, and the window raised over everything.
  Top,
}

/// Every step of registering a screen's thumbnails, bottom to top, as a
/// host's thumbnails stack in the order they're registered.
///
/// `scenes` holds each scene's window count, when the layout has scenes:
/// under the cards, or over them in a list (`is_list`), as they lift off
/// its selected card. The workspace `shown`, registered already, is left
/// out: its scene, its card, or both in a list. A list's shown scene
/// comes again all the same, to rise over the cards registered after it.
pub(super) fn registrations(
  scenes: Option<&[usize]>,
  cards: usize,
  shown: Option<usize>,
  is_list: bool,
) -> VecDeque<Registration> {
  let scene_windows = |left_out: Option<usize>| {
    scenes
      .unwrap_or_default()
      .iter()
      .enumerate()
      .filter(move |(scene, _)| Some(*scene) != left_out)
      .flat_map(|(scene, &count)| {
        (0..count)
          .map(move |window| Registration::SceneWindow { scene, window })
      })
  };
  let cards = |left_out: Option<usize>| {
    (0..cards)
      .filter(move |card| Some(*card) != left_out)
      .map(Registration::Card)
  };

  let mut steps = VecDeque::new();
  match scenes {
    Some(_) if is_list => {
      steps.extend(cards(shown));
      steps.extend(scene_windows(None));
      steps.push_back(Registration::SceneMarks);
    }
    Some(_) => {
      steps.extend(scene_windows(shown));
      steps.push_back(Registration::SceneMarks);
      steps.extend(cards(None));
    }
    None => steps.extend(cards(shown)),
  }
  steps.push_back(Registration::Top);
  steps
}

/// How long each step of one piece of work took, for a debug log line,
/// e.g. the steps of opening the overview.
#[derive(Debug)]
pub(super) struct StepTimes {
  last: Instant,
  steps: Vec<(&'static str, Duration)>,
}

impl StepTimes {
  pub fn start() -> Self {
    Self {
      last: Instant::now(),
      steps: Vec::new(),
    }
  }

  /// Ends step `label`, which ran since the last one ended.
  pub fn step(&mut self, label: &'static str) {
    let now = Instant::now();
    self
      .steps
      .push((label, now.saturating_duration_since(self.last)));
    self.last = now;
  }

  /// The steps as `label 1.2 ms, ...`, in the order they ran.
  pub fn summary(&self) -> String {
    format_steps(&self.steps)
  }
}

fn format_steps(steps: &[(&'static str, Duration)]) -> String {
  steps
    .iter()
    .map(|(label, took)| {
      format!("{label} {:.1} ms", took.as_secs_f64() * 1000.0)
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// Ticks after an open whose work is logged: the first frames are where
/// an open's deferred work lands.
pub(super) const LOGGED_OPEN_TICKS: u32 = 3;

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::{
    draw_order, format_steps, registrations, DrawBudget, FrameTime,
    Registration, CARD_DRAWS_PER_FRAME,
  };

  #[test]
  fn steps_are_listed_in_order() {
    let steps = [
      ("backdrop", Duration::from_micros(12_340)),
      ("cards", Duration::from_micros(500)),
    ];
    assert_eq!(format_steps(&steps), "backdrop 12.3 ms, cards 0.5 ms");
    assert_eq!(format_steps(&[]), "");
  }

  /// A start after a pause counts from then, not from the last frame, and
  /// an earlier vblank estimate after it doesn't take the time back.
  #[test]
  fn a_start_after_a_pause_counts_from_then() {
    let frame = Instant::now();
    let mut time = FrameTime::new(frame);

    let later = frame + Duration::from_secs(5);
    let started = time.start(later);
    assert_eq!(started, later);
    assert!(time.since(started).abs() < f32::EPSILON);

    time.advance(frame + Duration::from_millis(4_997));
    assert!(time.since(started).abs() < f32::EPSILON, "never back");

    time.advance(later + Duration::from_millis(16));
    assert!((time.since(started) - 16.0).abs() < 0.01);
  }

  #[test]
  fn cards_are_drawn_selected_first_then_around() {
    assert_eq!(draw_order(4, 2).collect::<Vec<_>>(), vec![2, 3, 0, 1]);
    assert_eq!(draw_order(3, 9).collect::<Vec<_>>(), vec![2, 0, 1]);
    assert_eq!(draw_order(0, 0).count(), 0);
  }

  /// A frame draws a few cards and leaves the rest behind; forced, it
  /// draws them all.
  #[test]
  fn a_frame_draws_a_few_cards_unless_forced() {
    let mut budget = DrawBudget::new(false);
    for _ in 0..CARD_DRAWS_PER_FRAME {
      assert!(budget.take());
    }
    assert!(!budget.is_behind());
    assert!(!budget.take());
    assert!(budget.is_behind());

    let mut forced = DrawBudget::new(true);
    assert!((0..20).all(|_| forced.take()));
    assert!(!forced.is_behind());
  }

  /// Scenes' windows, then their marks, then cards, then what's on top,
  /// the shown workspace's scene left out.
  #[test]
  fn registers_bottom_to_top_but_the_shown_scene() {
    use Registration::{Card, SceneMarks, SceneWindow, Top};

    let steps = registrations(Some(&[1, 2, 1]), 3, Some(1), false);
    assert_eq!(
      steps.into_iter().collect::<Vec<_>>(),
      vec![
        SceneWindow {
          scene: 0,
          window: 0
        },
        SceneWindow {
          scene: 2,
          window: 0
        },
        SceneMarks,
        Card(0),
        Card(1),
        Card(2),
        Top,
      ]
    );
  }

  /// Without scenes, the shown workspace's card is what's left out.
  #[test]
  fn registers_the_cards_but_the_shown_one_without_scenes() {
    use Registration::{Card, Top};

    let steps = registrations(None, 3, Some(1), true);
    assert_eq!(
      steps.into_iter().collect::<Vec<_>>(),
      vec![Card(0), Card(2), Top]
    );

    let all = registrations(None, 2, None, true);
    assert_eq!(
      all.into_iter().collect::<Vec<_>>(),
      vec![Card(0), Card(1), Top]
    );
  }

  /// A list's scenes lift off its cards, so they go over them, the shown
  /// one's windows again so they rise over the cards after them.
  #[test]
  fn registers_a_lists_scenes_over_its_cards() {
    use Registration::{Card, SceneMarks, SceneWindow, Top};

    let steps = registrations(Some(&[1, 1]), 2, Some(1), true);
    assert_eq!(
      steps.into_iter().collect::<Vec<_>>(),
      vec![
        Card(0),
        SceneWindow {
          scene: 0,
          window: 0
        },
        SceneWindow {
          scene: 1,
          window: 0
        },
        SceneMarks,
        Top,
      ]
    );
  }
}
