//! Rows of cards, as large as the room lets them be.

use super::{Arranged, Pose, Room};

/// Every card in rows in the middle of the room, in reading order, a last
/// row short of cards centered under the rest: `columns` of them, or else
/// as many as show the cards largest, the fewest on a tie.
#[allow(clippy::cast_precision_loss)]
pub(super) fn arrange(
  room: &Room,
  count: usize,
  columns: Option<usize>,
) -> Arranged {
  if count == 0 {
    return Arranged {
      poses: Vec::new(),
      columns: 1,
    };
  }

  let columns = columns.map_or_else(
    || {
      (1..=count)
        .fold((1, f32::MIN), |best, columns| {
          let scale = fit(room, count, columns);
          if scale > best.1 {
            (columns, scale)
          } else {
            best
          }
        })
        .0
    },
    |columns| columns.clamp(1, count),
  );
  let rows = count.div_ceil(columns);
  let scale = fit(room, count, columns).min(1.0);

  let [left, top, width, height] = room.area;
  let (card_width, card_height) =
    (room.card.0 * scale, room.card.1 * scale);
  let cell_height = card_height + room.label;
  let grid_height =
    cell_height * rows as f32 + room.gap * (rows as f32 - 1.0);
  let grid_top = top + (height - grid_height).max(0.0) / 2.0;
  let row_width = |cards: usize| {
    card_width * cards as f32 + room.gap * (cards as f32 - 1.0)
  };

  let poses = (0..count)
    .map(|index| {
      let (row, column) = (index / columns, index % columns);
      let in_row = (count - row * columns).min(columns);
      let row_left = left + (width - row_width(in_row)) / 2.0;
      Pose::flat(
        (
          row_left
            + (card_width + room.gap) * column as f32
            + card_width / 2.0,
          grid_top
            + (cell_height + room.gap) * row as f32
            + card_height / 2.0,
        ),
        scale,
      )
    })
    .collect();

  Arranged { poses, columns }
}

/// The scale `count` cards fit the room at in `columns` columns, each
/// with its name under it. Uncapped, so shapes that would all fit at 1
/// are still told apart.
#[allow(clippy::cast_precision_loss)]
fn fit(room: &Room, count: usize, columns: usize) -> f32 {
  let rows = count.div_ceil(columns);
  let (across, down) = (columns as f32, rows as f32);
  let [_, _, width, height] = room.area;
  let by_width =
    (width - room.gap * (across - 1.0)) / (across * room.card.0);
  let by_height = (height - room.gap * (down - 1.0) - room.label * down)
    / (down * room.card.1);
  by_width.min(by_height).max(0.01)
}

#[cfg(test)]
mod tests {
  use super::arrange;
  use crate::overview_v2::layout::{corners, tests::ROOM};

  #[test]
  fn cards_stay_apart_inside_the_room() {
    for count in 1..=14 {
      let arranged = arrange(&ROOM, count, None);
      assert_eq!(arranged.poses.len(), count);
      let quads = arranged
        .poses
        .iter()
        .map(|pose| corners(pose, &ROOM).expect("in front"))
        .collect::<Vec<_>>();
      let [left, top, width, height] = ROOM.area;

      for (index, quad) in quads.iter().enumerate() {
        assert!(quad[0].0 >= left - 0.5 && quad[0].1 >= top - 0.5);
        assert!(
          quad[2].0 <= left + width + 0.5
            && quad[2].1 + ROOM.label <= top + height + 0.5,
          "{count} cards: card {index} leaves the room"
        );
        for other in &quads[index + 1..] {
          let apart = quad[2].0 <= other[0].0 + 0.5
            || other[2].0 <= quad[0].0 + 0.5
            || quad[2].1 <= other[0].1 + 0.5
            || other[2].1 <= quad[0].1 + 0.5;
          assert!(apart, "{count} cards overlap");
        }
      }
    }
  }

  #[test]
  fn wide_cards_take_more_columns_and_short_rows_center() {
    assert_eq!(arrange(&ROOM, 1, None).columns, 1);
    assert_eq!(arrange(&ROOM, 4, None).columns, 2);
    assert_eq!(arrange(&ROOM, 9, None).columns, 3);

    // Three columns, two rows: the last card sits under the middle one.
    let arranged = arrange(&ROOM, 4, Some(3));
    assert_eq!(arranged.columns, 3);
    let (middle, last) = (arranged.poses[1], arranged.poses[3]);
    assert!((middle.x - last.x).abs() < 0.01);
    assert!(last.y > middle.y);
  }

  #[test]
  fn set_columns_are_kept_within_the_cards() {
    assert_eq!(arrange(&ROOM, 2, Some(6)).columns, 2);
    assert!(arrange(&ROOM, 0, None).poses.is_empty());
  }

  #[test]
  fn cards_never_grow_past_their_real_size() {
    let arranged = arrange(&ROOM, 1, None);
    assert!(arranged.poses[0].scale <= 1.0);
  }
}
