//! The colors along a window's trailing edges, which its stand-in fills
//! the part of its frame with that its app has yet to draw (see
//! `WindowPeek::place_filled`).

use crate::Color;

/// Most bands an edge is told apart in, before the one it goes on in (see
/// [`EdgeColors`]).
const MAX_SEEN_BANDS: usize = 5;

/// Most bands along an edge.
pub(crate) const MAX_BANDS: usize = MAX_SEEN_BANDS + 1;

/// Shortest stretch of one color that is a band of its own, at 100%
/// scale: under a title bar's, a status bar's or a sidebar's, over a
/// separator's, a line of text's or an icon's.
const MIN_BAND_LENGTH: f32 = 14.0;

/// How many [`MIN_BAND_LENGTH`]s without one color, e.g. across a picture,
/// are a band of their own, in the color most of them have.
const MIN_MIXED_LENGTHS: usize = 4;

/// Largest difference, per channel, between two colors taken for the same
/// one: over a see-through window's noise, under two panes of a dark app.
const SAME_COLOR: u8 = 6;

/// Bits dropped from each channel to bucket pixels by color.
///
/// Steps of 32 absorb a see-through window's backdrop noise, which leaves
/// no two pixels alike, yet keep a ring's or another window's color apart
/// from it; the bucket's mean then restores the precision.
const BUCKET_SHIFT: u32 = 5;

/// Red, green and blue.
pub(crate) type Rgb = [u8; 3];

/// The colors along a window's right edge, from the top of its frame, and
/// along its bottom edge, from its left: bands such as its title bar's,
/// its page's and its status bar's.
///
/// Each edge's last band goes on past the window, in the color of its
/// longest: a window growing both ways isn't filled in its status bar's.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeColors {
  pub(crate) right: Vec<Band>,
  pub(crate) bottom: Vec<Band>,
}

impl EdgeColors {
  /// Both edges in one `color`.
  #[must_use]
  pub fn flat(color: Color) -> Self {
    let band = Band {
      until: i32::MAX,
      color,
    };
    Self {
      right: vec![band],
      bottom: vec![band],
    }
  }
}

/// A stretch of one color along an edge, from where the one before ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Band {
  /// Where it ends, from the edge's start.
  pub(crate) until: i32,
  pub(crate) color: Color,
}

/// Rows along an edge, from `from` up to `to`, in about one color.
#[derive(Clone, Copy, Debug)]
struct Run {
  from: usize,
  to: usize,
  color: Rgb,
}

impl Run {
  fn len(&self) -> usize {
    self.to - self.from
  }
}

/// The bands along an edge `length` long, each of `rows` the color across
/// it at a pixel of it from `start` on, of a window at `scale`. None
/// without rows.
pub(crate) fn bands_along(
  rows: &[Rgb],
  start: i32,
  length: i32,
  scale: f32,
) -> Vec<Band> {
  #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
  let min_length = (MIN_BAND_LENGTH * scale).max(1.0) as usize;
  let mut bands = seen_bands(rows, min_length);
  while bands.len() > MAX_SEEN_BANDS {
    drop_shortest(&mut bands);
  }

  let Some((longest, last)) = bands
    .iter()
    .copied()
    .reduce(|longest, band| {
      if band.len() > longest.len() {
        band
      } else {
        longest
      }
    })
    .zip(bands.last().copied())
  else {
    return Vec::new();
  };

  let mut placed = bands
    .iter()
    .map(|band| Band {
      until: i32::try_from(band.to)
        .map_or(length, |to| start.saturating_add(to)),
      color: to_color(band.color),
    })
    .collect::<Vec<_>>();
  if is_same(longest.color, last.color) {
    placed.pop();
  } else if let Some(last) = placed.last_mut() {
    last.until = length;
  }
  placed.push(Band {
    until: i32::MAX,
    color: to_color(longest.color),
  });
  placed
}

/// The bands `rows` fall into, each starting where the one before ends:
/// runs of one color at least `min_length` long, and mixed stretches
/// several times that. What is shorter goes with the band before it.
fn seen_bands(rows: &[Rgb], min_length: usize) -> Vec<Run> {
  let mut bands = Vec::new();
  let mut taken = 0;
  for run in runs(rows).into_iter().filter(|run| run.len() >= min_length) {
    add_mixed(&mut bands, rows, taken..run.from, min_length);
    add_band(&mut bands, run.to, run.color);
    taken = run.to;
  }
  add_mixed(&mut bands, rows, taken..rows.len(), min_length);

  // Neither one color nor long enough to be a mix.
  if bands.is_empty() {
    if let Some(color) = dominant_color(rows) {
      add_band(&mut bands, rows.len(), color);
    }
  }
  bands
}

/// Splits `rows` wherever the color changes from the run's so far.
fn runs(rows: &[Rgb]) -> Vec<Run> {
  let mut runs: Vec<Run> = Vec::new();
  for (index, &color) in rows.iter().enumerate() {
    match runs.last_mut() {
      Some(run) if is_same(run.color, color) => run.to = index + 1,
      _ => runs.push(Run {
        from: index,
        to: index + 1,
        color,
      }),
    }
  }
  runs
}

/// Ends the last of `bands` after `mixed`, which has no run of one color,
/// or adds a band for it if it is long enough.
fn add_mixed(
  bands: &mut Vec<Run>,
  rows: &[Rgb],
  mixed: std::ops::Range<usize>,
  min_length: usize,
) {
  if mixed.len() >= MIN_MIXED_LENGTHS * min_length {
    if let Some(color) = dominant_color(&rows[mixed.clone()]) {
      add_band(bands, mixed.end, color);
    }
  } else if let Some(last) = bands.last_mut() {
    last.to = mixed.end;
  }
}

/// Adds a band of `color` up to `to` after `bands`, or has the last go on
/// that far if it is the same color.
fn add_band(bands: &mut Vec<Run>, to: usize, color: Rgb) {
  match bands.last_mut() {
    Some(last) if is_same(last.color, color) => last.to = to,
    last => {
      let from = last.map_or(0, |last| last.to);
      bands.push(Run { from, to, color });
    }
  }
}

/// Gives the shortest of `bands` to the longer one beside it.
fn drop_shortest(bands: &mut Vec<Run>) {
  let Some((index, _)) =
    bands.iter().enumerate().min_by_key(|(_, band)| band.len())
  else {
    return;
  };

  let dropped = bands.remove(index);
  let before = index.checked_sub(1).map(|index| bands[index].len());
  let after = bands.get(index).map(Run::len);
  if after > before {
    bands[index].from = dropped.from;
  } else if let Some(before) = index.checked_sub(1) {
    bands[before].to = dropped.to;
  }

  // The two around it may be one color, e.g. a page on both sides of a
  // toolbar.
  let merged = std::mem::take(bands);
  for band in merged {
    add_band(bands, band.to, band.color);
  }
}

fn is_same(a: Rgb, b: Rgb) -> bool {
  a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= SAME_COLOR)
}

fn to_color([r, g, b]: Rgb) -> Color {
  Color { r, g, b, a: 255 }
}

/// The mean of the most common color bucket among `pixels`, or `None` for
/// no pixels.
///
/// A tie goes to the bucket seen first.
pub(crate) fn dominant_color(pixels: &[Rgb]) -> Option<Rgb> {
  // Per bucket: its key, member count and channel sums.
  let mut buckets: Vec<(Rgb, u32, [u32; 3])> = Vec::new();

  for pixel in pixels {
    let key = pixel.map(|channel| channel >> BUCKET_SHIFT);
    let channels = pixel.map(u32::from);

    match buckets.iter_mut().find(|(k, ..)| *k == key) {
      Some((_, count, sums)) => {
        *count += 1;
        for (sum, channel) in sums.iter_mut().zip(channels) {
          *sum += channel;
        }
      }
      None => buckets.push((key, 1, channels)),
    }
  }

  let (_, count, sums) = buckets.into_iter().reduce(|best, bucket| {
    if bucket.1 > best.1 {
      bucket
    } else {
      best
    }
  })?;
  #[allow(clippy::cast_possible_truncation)]
  Some(sums.map(|sum| ((sum + count / 2) / count) as u8))
}

#[cfg(test)]
mod tests {
  use super::*;

  const TITLE: Rgb = [32, 32, 32];
  const PAGE: Rgb = [255, 255, 255];
  const STATUS: Rgb = [0, 120, 212];

  /// `(until, red)` of each band along an edge of `rows`, 4 px short of
  /// either end.
  fn bands(rows: &[Rgb]) -> Vec<(i32, u8)> {
    let length = i32::try_from(rows.len()).unwrap_or(0) + 8;
    bands_along(rows, 4, length, 1.0)
      .iter()
      .map(|band| (band.until, band.color.r))
      .collect()
  }

  fn rows(parts: &[(usize, Rgb)]) -> Vec<Rgb> {
    parts
      .iter()
      .flat_map(|(count, color)| std::iter::repeat_n(*color, *count))
      .collect()
  }

  /// A title bar, page and status bar are a band each, and a window grown
  /// past them goes on in the page's color, not the status bar's.
  #[test]
  fn an_edge_falls_into_the_apps_parts() {
    assert_eq!(
      bands(&rows(&[(28, TITLE), (500, PAGE), (18, STATUS)])),
      [(32, 32), (532, 255), (554, 0), (i32::MAX, 255)]
    );
    assert_eq!(
      bands(&rows(&[(28, TITLE), (500, PAGE)])),
      [(32, 32), (i32::MAX, 255)]
    );
    assert_eq!(bands(&rows(&[(500, PAGE)])), [(i32::MAX, 255)]);
    assert!(bands(&[]).is_empty());
  }

  /// A separator, an icon or a line of text is no band.
  #[test]
  fn what_is_short_goes_with_the_band_before_it() {
    assert_eq!(
      bands(&rows(&[
        (28, TITLE),
        (1, STATUS),
        (200, PAGE),
        (12, STATUS),
        (200, PAGE),
      ])),
      [(33, 32), (i32::MAX, 255)]
    );
  }

  /// A page of text, never one color for long, has its background's.
  #[test]
  fn a_mixed_stretch_has_the_color_most_of_it_has() {
    let text = (0..20).flat_map(|_| rows(&[(12, PAGE), (6, TITLE)]));
    let edge = rows(&[(28, TITLE)]).into_iter().chain(text);

    assert_eq!(
      bands(&edge.collect::<Vec<_>>()),
      [(32, 32), (i32::MAX, 255)]
    );
  }

  /// See-through, a window's rows are never quite the same color, yet one
  /// band.
  #[test]
  fn noise_is_one_band() {
    let noisy = (0..300u16)
      .map(|i| [40 + u8::try_from(i % 5).unwrap_or(0), 44, 52])
      .collect::<Vec<_>>();

    assert_eq!(bands(&noisy), [(i32::MAX, 40)]);
  }

  /// An edge of many colors keeps its longest few, those around a dropped
  /// one put together if they are the same.
  #[test]
  fn a_busy_edge_keeps_its_longest_bands() {
    let many = (0..8u8)
      .flat_map(|i| rows(&[(40 + usize::from(i), [i * 30, 0, 0])]))
      .collect::<Vec<_>>();
    assert!(bands(&many).len() <= MAX_BANDS);

    let mut split = vec![
      Run {
        from: 0,
        to: 100,
        color: PAGE,
      },
      Run {
        from: 100,
        to: 120,
        color: STATUS,
      },
      Run {
        from: 120,
        to: 300,
        color: PAGE,
      },
    ];
    drop_shortest(&mut split);
    assert_eq!(split.len(), 1);
    assert_eq!((split[0].from, split[0].to), (0, 300));
  }

  #[test]
  fn noisy_content_beats_a_smaller_flat_intruder() {
    // A see-through window's edge: no two pixels alike.
    let mut pixels: Vec<Rgb> = (0..40u8)
      .map(|i| [40 + i % 7, 44 + i / 7, 52 + i % 5])
      .collect();
    // A border ring's flat color crossing it.
    pixels.extend(std::iter::repeat_n([0, 200, 80], 24));

    let [r, g, b] = dominant_color(&pixels).expect("pixels were sampled");
    assert!((40..47).contains(&r), "{r}");
    assert!((44..51).contains(&g), "{g}");
    assert!((52..59).contains(&b), "{b}");
  }

  #[test]
  fn a_clearly_dominant_color_wins_exactly() {
    let mut pixels = vec![[30, 30, 30]; 50];
    pixels.extend((0..14u8).map(|i| [200, 10 * i, 255 - 10 * i]));

    assert_eq!(dominant_color(&pixels), Some([30, 30, 30]));
    assert!(dominant_color(&[]).is_none());
  }
}
