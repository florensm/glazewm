//! Where an exposé puts a workspace's windows on its card: side by side,
//! none over another. Pure, in the card's own pixels.

use super::{
  input::Direction, layout::Area, style::OverviewExposeStyle,
  window_visual::ExposeLook,
};

/// Rounds of pushing apart and rescaling, for the cluster's gap to settle
/// at the scale it ends up at.
const ROUNDS: usize = 6;

/// Most sweeps over every pair a round of pushing apart takes.
const SWEEPS: usize = 500;

/// How small a cluster shows a window, against the grid, before the grid
/// takes its place.
const LEAST_OF_GRID: f32 = 0.6;

/// How much further a window off to the side counts than one straight
/// ahead, for the arrow keys.
const ASIDE_WEIGHT: f32 = 2.0;

/// Where each of `windows`, at their size on screen, goes on a card of
/// `card` size as `how` arranges them, in the order given. None shows
/// larger than on screen.
pub(super) fn arrange(
  windows: &[Area],
  card: (f32, f32),
  how: &ExposeLook,
) -> Vec<Area> {
  if windows.is_empty() {
    return Vec::new();
  }
  let windows = windows
    .iter()
    .map(|&(x, y, w, h)| (x, y, w.max(1.0), h.max(1.0)))
    .collect::<Vec<_>>();
  let (width, height) = (card.0 * how.max_size, card.1 * how.max_size);
  let area = (
    (card.0 - width) / 2.0,
    (card.1 - height) / 2.0,
    width,
    height,
  );

  match how.style {
    OverviewExposeStyle::Off => windows,
    OverviewExposeStyle::Cluster => {
      let clustered =
        cluster(&windows, area, how.gap, how.small_window_boost);
      // Many windows on one spot can only be pushed out into a thin line.
      let gridded = grid(&windows, area, how.gap);
      if smallest_scale(&windows, &clustered)
        < LEAST_OF_GRID * smallest_scale(&windows, &gridded)
      {
        gridded
      } else {
        clustered
      }
    }
    OverviewExposeStyle::Grid => grid(&windows, area, how.gap),
    OverviewExposeStyle::Rows => rows(&windows, area, how.gap),
  }
}

/// The window of `windows` the arrow key `direction` goes to from window
/// `from`: the nearest that way, those straight ahead first; `None` past
/// the last. Without `from`, the first one coming in that way.
pub(super) fn beside(
  windows: &[Area],
  from: Option<usize>,
  direction: Direction,
) -> Option<usize> {
  // How far along `direction` a window's middle is, and across it.
  let place = |window: &Area| {
    let (x, y) = center(window);
    match direction {
      Direction::Left => (-x, y),
      Direction::Right => (x, y),
      Direction::Up => (-y, x),
      Direction::Down => (y, x),
    }
  };
  let nearest = |scored: &mut dyn Iterator<Item = (usize, f32)>| {
    scored
      .min_by(|(_, a), (_, b)| a.total_cmp(b))
      .map(|(index, _)| index)
  };

  let Some(from) = from else {
    return nearest(
      &mut windows
        .iter()
        .enumerate()
        .map(|(index, window)| (index, place(window).0)),
    );
  };
  let (from_along, from_across) = place(windows.get(from)?);
  nearest(
    &mut windows.iter().enumerate().filter_map(|(index, window)| {
      let (along, across) = place(window);
      let (ahead, aside) =
        (along - from_along, (across - from_across).abs());
      // Further aside than ahead is another direction's.
      (index != from && ahead > 1.0 && aside <= ahead * ASIDE_WEIGHT)
        .then_some((index, ahead + aside * ASIDE_WEIGHT))
    }),
  )
}

/// The smallest scale any of `windows` shows at in `rects`.
fn smallest_scale(windows: &[Area], rects: &[Area]) -> f32 {
  windows
    .iter()
    .zip(rects)
    .map(|(window, rect)| rect.2 / window.2)
    .fold(f32::INFINITY, f32::min)
}

fn center(&(x, y, w, h): &Area) -> (f32, f32) {
  (x + w / 2.0, y + h / 2.0)
}

/// `size` about the middle `at`.
fn about((x, y): (f32, f32), (w, h): (f32, f32)) -> Area {
  (x - w / 2.0, y - h / 2.0, w, h)
}

/// All of `windows` scaled alike, each about where it sits among the
/// others, pushed apart only where they'd be under `gap` apart, centered
/// on `area`. Windows under half its size grow by up to `boost` first.
fn cluster(
  windows: &[Area],
  area: Area,
  gap: f32,
  boost: f32,
) -> Vec<Area> {
  let half = (area.2 * area.3 / 2.0).max(1.0);
  let mut rects = windows
    .iter()
    .map(|window| {
      let small = 1.0 - (window.2 * window.3 / half).min(1.0);
      let grown = 1.0 + boost * small;
      about(center(window), (window.2 * grown, window.3 * grown))
    })
    .collect::<Vec<_>>();

  // The gap is the card's, so it is wider before the scaling, which
  // pushing apart lowers.
  let mut scale = fit_scale(&rects, area);
  for _ in 0..ROUNDS {
    separate(&mut rects, gap / scale.max(0.01));
    let next = fit_scale(&rects, area);
    let is_settled = (next - scale).abs() <= scale * 0.01;
    scale = next;
    if is_settled {
      break;
    }
  }

  let ((from_x, from_y), (to_x, to_y)) =
    (center(&bounds(&rects)), center(&area));
  rects
    .iter()
    .zip(windows)
    .map(|(rect, window)| {
      let (x, y) = center(rect);
      let shown = (rect.2 * scale / window.2).min(1.0);
      about(
        (to_x + (x - from_x) * scale, to_y + (y - from_y) * scale),
        (window.2 * shown, window.3 * shown),
      )
    })
    .collect()
}

/// Pushes `rects` apart until all are at least `gap` apart, each pair
/// along the axis they overlap least on.
fn separate(rects: &mut [Area], gap: f32) {
  // Pairwise pushes, fine for the dozens of windows on a workspace.
  for _ in 0..SWEEPS {
    let mut is_moved = false;
    for a in 0..rects.len() {
      for b in a + 1..rects.len() {
        let ((ax, ay), (bx, by)) = (center(&rects[a]), center(&rects[b]));
        let over_x =
          f32::midpoint(rects[a].2, rects[b].2) + gap - (bx - ax).abs();
        let over_y =
          f32::midpoint(rects[a].3, rects[b].3) + gap - (by - ay).abs();
        // A hair's overlap is left, for rounding never to push forever.
        if over_x <= 0.01 || over_y <= 0.01 {
          continue;
        }
        is_moved = true;
        // On one spot (a stack's tabs), the later goes right or down.
        let side = |from: f32, to: f32| if to < from { -0.5 } else { 0.5 };
        if over_x <= over_y {
          let push = over_x * side(ax, bx);
          rects[a].0 -= push;
          rects[b].0 += push;
        } else {
          let push = over_y * side(ay, by);
          rects[a].1 -= push;
          rects[b].1 += push;
        }
      }
    }
    if !is_moved {
      break;
    }
  }
}

/// The scale all of `rects` fit in `area` at, at most their own size.
fn fit_scale(rects: &[Area], area: Area) -> f32 {
  let (_, _, width, height) = bounds(rects);
  (area.2 / width.max(1.0))
    .min(area.3 / height.max(1.0))
    .clamp(0.0, 1.0)
}

fn bounds(rects: &[Area]) -> Area {
  let (left, top, right, bottom) = rects.iter().fold(
    (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
    |(left, top, right, bottom), &(x, y, w, h)| {
      (left.min(x), top.min(y), right.max(x + w), bottom.max(y + h))
    },
  );
  (left, top, right - left, bottom - top)
}

/// The order `windows` read in, left to right along lines going down: a
/// window starts a new line once its middle is under the bottom of the
/// line's first.
fn reading_order(windows: &[Area]) -> Vec<usize> {
  let mut order = (0..windows.len()).collect::<Vec<_>>();
  order.sort_by(|&a, &b| {
    center(&windows[a]).1.total_cmp(&center(&windows[b]).1)
  });

  let mut lines: Vec<(f32, Vec<usize>)> = Vec::new();
  for index in order {
    let window = &windows[index];
    match lines.last_mut() {
      Some((bottom, line)) if center(window).1 < *bottom => {
        line.push(index);
      }
      _ => lines.push((window.1 + window.3, vec![index])),
    }
  }
  lines
    .into_iter()
    .flat_map(|(_, mut line)| {
      line.sort_by(|&a, &b| {
        center(&windows[a]).0.total_cmp(&center(&windows[b]).0)
      });
      line
    })
    .collect()
}

/// `windows` in even cells over `area`, `gap` apart, in reading order,
/// each fit to its cell; as many columns as show them largest, a short
/// last row centered.
#[allow(clippy::cast_precision_loss)]
fn grid(windows: &[Area], area: Area, gap: f32) -> Vec<Area> {
  let count = windows.len();
  let cell = |columns: usize| {
    let lines = count.div_ceil(columns);
    (
      ((area.2 - gap * (columns - 1) as f32) / columns as f32).max(1.0),
      ((area.3 - gap * (lines - 1) as f32) / lines as f32).max(1.0),
    )
  };
  let fit = |window: &Area, cell: (f32, f32)| {
    (cell.0 / window.2).min(cell.1 / window.3).min(1.0)
  };
  let score = |columns: usize| {
    let cell = cell(columns);
    windows.iter().map(|window| fit(window, cell)).sum::<f32>()
  };
  // The fewest columns of those showing them alike.
  let columns = (1..=count)
    .rev()
    .max_by(|&a, &b| score(a).total_cmp(&score(b)))
    .unwrap_or(1);

  let (cell_width, cell_height) = cell(columns);
  let mut rects = windows.to_vec();
  for (at, index) in reading_order(windows).into_iter().enumerate() {
    let (line, column) = (at / columns, at % columns);
    let in_line = columns.min(count - line * columns);
    let line_width =
      cell_width * in_line as f32 + gap * (in_line - 1) as f32;
    let middle = (
      area.0
        + (area.2 - line_width) / 2.0
        + column as f32 * (cell_width + gap)
        + cell_width / 2.0,
      area.1 + line as f32 * (cell_height + gap) + cell_height / 2.0,
    );
    let window = &windows[index];
    let scale = fit(window, (cell_width, cell_height));
    rects[index] = about(middle, (window.2 * scale, window.3 * scale));
  }
  rects
}

/// `windows` in centered rows over `area`, `gap` apart, in reading order,
/// all as tall as each other; as many rows as show them tallest.
#[allow(clippy::cast_precision_loss)]
fn rows(windows: &[Area], area: Area, gap: f32) -> Vec<Area> {
  let order = reading_order(windows);
  let aspect = |index: usize| windows[index].2 / windows[index].3;
  let height_of = |rows: &[&[usize]]| {
    let tallest =
      (area.3 - gap * (rows.len() - 1) as f32) / rows.len() as f32;
    rows
      .iter()
      .map(|row| {
        let aspects = row.iter().map(|&index| aspect(index)).sum::<f32>();
        (area.2 - gap * (row.len() - 1) as f32) / aspects
      })
      .fold(tallest, f32::min)
      .max(1.0)
  };

  let mut best = (vec![order.as_slice()], 0.0);
  for count in 1..=order.len() {
    let split = split_rows(&order, count, aspect);
    let height = height_of(&split);
    if height > best.1 {
      best = (split, height);
    }
  }
  let (split, height) = best;

  // No window grows past its size, so rows of small ones are shorter.
  let size = |index: usize| {
    let height = height.min(windows[index].3);
    (height * aspect(index), height)
  };
  let heights = split
    .iter()
    .map(|row| row.iter().map(|&i| size(i).1).fold(0.0, f32::max))
    .collect::<Vec<_>>();
  let total = heights.iter().sum::<f32>() + gap * (split.len() - 1) as f32;

  let mut rects = windows.to_vec();
  let mut top = area.1 + (area.3 - total) / 2.0;
  for (row, row_height) in split.iter().zip(heights) {
    let width = row.iter().map(|&i| size(i).0).sum::<f32>()
      + gap * (row.len() - 1) as f32;
    let mut left = area.0 + (area.2 - width) / 2.0;
    for &index in *row {
      let (w, h) = size(index);
      rects[index] = (left, top + (row_height - h) / 2.0, w, h);
      left += w + gap;
    }
    top += row_height + gap;
  }
  rects
}

/// `order` cut into at most `count` rows about as wide as each other, by
/// their windows' `aspect`s.
#[allow(clippy::cast_precision_loss)]
fn split_rows(
  order: &[usize],
  count: usize,
  aspect: impl Fn(usize) -> f32,
) -> Vec<&[usize]> {
  let total = order.iter().map(|&index| aspect(index)).sum::<f32>();
  let ideal = total / count as f32;
  let mut rows = Vec::with_capacity(count);
  let (mut start, mut width) = (0, 0.0);
  for (at, &index) in order.iter().enumerate() {
    let wider = width + aspect(index);
    // The next window starts a row if this one is nearer done without.
    if at > start
      && rows.len() + 1 < count
      && (wider - ideal).abs() > (width - ideal).abs()
    {
      rows.push(&order[start..at]);
      (start, width) = (at, aspect(index));
    } else {
      width = wider;
    }
  }
  rows.push(&order[start..]);
  rows
}

#[cfg(test)]
mod tests {
  use super::{arrange, beside, bounds, center};
  use crate::overview::{
    input::Direction, layout::Area, style::OverviewExposeStyle,
    window_visual::ExposeLook,
  };

  const CARD: (f32, f32) = (1920.0, 1040.0);
  const STYLES: [OverviewExposeStyle; 3] = [
    OverviewExposeStyle::Cluster,
    OverviewExposeStyle::Grid,
    OverviewExposeStyle::Rows,
  ];

  fn look(style: OverviewExposeStyle) -> ExposeLook {
    ExposeLook {
      style,
      gap: 24.0,
      max_size: 0.9,
      small_window_boost: 0.0,
      ..ExposeLook::default()
    }
  }

  /// Tiles, floating windows over them, and a stack's tabs on one spot.
  fn desktops() -> Vec<Vec<Area>> {
    let tab = (970.0, 10.0, 940.0, 1020.0);
    vec![
      vec![(0.0, 0.0, 1920.0, 1040.0)],
      vec![(10.0, 10.0, 940.0, 1020.0), tab],
      vec![(10.0, 10.0, 940.0, 1020.0), tab, tab, tab],
      vec![
        (10.0, 10.0, 940.0, 1020.0),
        (970.0, 10.0, 940.0, 500.0),
        (970.0, 530.0, 940.0, 500.0),
        (600.0, 300.0, 700.0, 500.0),
        (100.0, 100.0, 300.0, 200.0),
      ],
      (0..9).map(|_| (0.0, 0.0, 1920.0, 1040.0)).collect(),
      // A scrolling workspace's strip, wider than its card.
      (0..5)
        .map(|at: u8| {
          (f32::from(at) * 960.0 - 1500.0, 10.0, 940.0, 1020.0)
        })
        .collect(),
    ]
  }

  #[test]
  fn no_windows_go_nowhere() {
    for style in STYLES {
      assert!(arrange(&[], CARD, &look(style)).is_empty());
    }
  }

  #[test]
  fn windows_lie_apart_on_the_card_in_their_shape() {
    for style in STYLES {
      for windows in desktops() {
        let rects = arrange(&windows, CARD, &look(style));
        assert_eq!(rects.len(), windows.len());
        for (at, (rect, window)) in rects.iter().zip(&windows).enumerate()
        {
          let what = format!("{style:?} {at}: {rect:?}");
          assert!(rect.0 >= 0.05 * CARD.0 - 1.0, "{what}");
          assert!(rect.1 >= 0.05 * CARD.1 - 1.0, "{what}");
          assert!(rect.0 + rect.2 <= 0.95 * CARD.0 + 1.0, "{what}");
          assert!(rect.1 + rect.3 <= 0.95 * CARD.1 + 1.0, "{what}");
          assert!(rect.2 <= window.2 + 0.1 && rect.2 > 60.0, "{what}");
          let shape = (rect.2 / rect.3) / (window.2 / window.3);
          assert!((shape - 1.0).abs() < 1e-3, "{what}");

          for other in &rects[at + 1..] {
            let (a, b) = (center(rect), center(other));
            let apart_x =
              (a.0 - b.0).abs() - f32::midpoint(rect.2, other.2);
            let apart_y =
              (a.1 - b.1).abs() - f32::midpoint(rect.3, other.3);
            assert!(apart_x.max(apart_y) > 22.0, "{what} {other:?}");
          }
        }
      }
    }
  }

  #[test]
  fn windows_sit_about_the_middle_of_the_card() {
    for style in [OverviewExposeStyle::Cluster, OverviewExposeStyle::Rows]
    {
      for windows in desktops() {
        let all = bounds(&arrange(&windows, CARD, &look(style)));
        let (x, y) = center(&all);
        assert!((x - CARD.0 / 2.0).abs() < 1.0, "{style:?} {all:?}");
        assert!((y - CARD.1 / 2.0).abs() < 1.0, "{style:?} {all:?}");
      }
    }
  }

  #[test]
  fn a_cluster_keeps_windows_where_they_sit_among_the_others() {
    let windows = &desktops()[3];
    let rects =
      arrange(windows, CARD, &look(OverviewExposeStyle::Cluster));
    let middles = rects.iter().map(center).collect::<Vec<_>>();
    assert!(middles[0].0 < middles[1].0, "the left tile stays left");
    assert!(middles[1].1 < middles[2].1, "the top tile stays on top");
  }

  #[test]
  fn a_boost_grows_small_windows_but_not_past_their_size() {
    let windows = [
      (0.0, 0.0, 1920.0, 1040.0),
      (100.0, 100.0, 1920.0, 1040.0),
      (800.0, 400.0, 400.0, 300.0),
    ];
    let plain = look(OverviewExposeStyle::Cluster);
    let boosted = ExposeLook {
      small_window_boost: 0.6,
      ..plain
    };
    let share = |how: &ExposeLook| {
      let rects = arrange(&windows, CARD, how);
      assert!(rects[2].2 <= 400.0);
      rects[2].2 / rects[0].2
    };
    assert!(share(&boosted) > share(&plain) * 1.3);
  }

  #[test]
  fn rows_are_as_tall_as_each_other_in_reading_order() {
    let windows = [
      (970.0, 530.0, 940.0, 500.0),
      (970.0, 10.0, 940.0, 500.0),
      (10.0, 10.0, 940.0, 500.0),
      (10.0, 530.0, 940.0, 500.0),
    ];
    let rects = arrange(&windows, CARD, &look(OverviewExposeStyle::Rows));
    assert!(rects.iter().all(|r| (r.3 - rects[0].3).abs() < 0.1));
    let (a, b) = (center(&rects[2]), center(&rects[1]));
    assert!(a.0 < b.0 && (a.1 - b.1).abs() < 0.1);
    assert!(center(&rects[3]).1 > a.1);
  }

  #[test]
  fn arrows_go_to_the_nearest_window_that_way() {
    let windows = [
      (0.0, 0.0, 100.0, 100.0),
      (120.0, 0.0, 100.0, 100.0),
      (240.0, 0.0, 100.0, 100.0),
      (0.0, 120.0, 100.0, 100.0),
      (120.0, 120.0, 100.0, 100.0),
    ];
    let go = |from, direction| beside(&windows, Some(from), direction);
    assert_eq!(go(0, Direction::Right), Some(1));
    assert_eq!(go(0, Direction::Down), Some(3));
    assert_eq!(go(4, Direction::Up), Some(1));
    assert_eq!(go(4, Direction::Left), Some(3));
    assert_eq!(go(2, Direction::Right), None);
    assert_eq!(go(0, Direction::Up), None);
  }

  #[test]
  fn arrows_come_in_on_the_near_side() {
    let windows = [(300.0, 0.0, 100.0, 100.0), (0.0, 200.0, 100.0, 100.0)];
    assert_eq!(beside(&windows, None, Direction::Right), Some(1));
    assert_eq!(beside(&windows, None, Direction::Left), Some(0));
    assert_eq!(beside(&windows, None, Direction::Down), Some(0));
    assert_eq!(beside(&[], None, Direction::Down), None);
  }
}
