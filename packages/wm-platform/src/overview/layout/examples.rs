//! The layout examples in `docs/config/Overview.md`, read from the docs
//! themselves, each checked for the shape it promises.

use serde::Deserialize;

use super::{
  arrange, corners,
  tests::{on_screen, ROOM},
  Pose,
};
use crate::overview::{
  model::OverviewScreen,
  style::{OverviewCards, OverviewLayout},
};

const DOCS: &str = include_str!("../../../../../docs/config/Overview.md");

#[derive(Deserialize)]
struct Example {
  overview: OverviewCards,
}

/// The cards of the layout example `name`: its first YAML block, every
/// key in it one the config reads.
fn example(name: &str) -> OverviewCards {
  under(&format!("##### {name}\n"))
}

/// The cards of the first YAML block under `heading`, every key in it one
/// the config reads.
fn under(heading: &str) -> OverviewCards {
  let name = heading.trim();
  // `.gitattributes` checks the docs out with CRLF line ends.
  let docs = DOCS.replace("\r\n", "\n");
  let after = docs
    .split_once(heading)
    .unwrap_or_else(|| panic!("no example {name}"))
    .1;
  let yaml = after
    .split_once("```yaml\n")
    .and_then(|(_, rest)| rest.split_once("\n```"))
    .unwrap_or_else(|| panic!("no YAML under {name}"))
    .0;
  let mut unknown = Vec::new();
  let example: Example = serde_ignored::deserialize(
    serde_yaml::Deserializer::from_str(yaml),
    |path| unknown.push(path.to_string()),
  )
  .unwrap_or_else(|err| panic!("{name}: {err}"));
  assert_eq!(unknown, Vec::<String>::new(), "{name}");
  example.overview
}

fn layout(name: &str) -> OverviewLayout {
  example(name).layout
}

fn poses(name: &str, count: usize, front: usize) -> Vec<Pose> {
  arrange(&example(name), &ROOM, count, front).poses
}

fn close(a: f32, b: f32) -> bool {
  (a - b).abs() < 0.5
}

/// Whether every card shown lies on the screen.
fn shown_on_screen(poses: &[Pose]) -> bool {
  poses
    .iter()
    .filter(|pose| pose.opacity > 0.0)
    .all(|pose| corners(pose, &ROOM).is_some_and(|quad| on_screen(&quad)))
}

#[test]
fn the_grid_is_the_default_layout() {
  assert_eq!(layout("Grid"), OverviewLayout::grid());
  assert_eq!(OverviewCards::default().layout, OverviewLayout::grid());
}

#[test]
fn a_grid_fills_rows_in_reading_order_about_the_middle() {
  let cards = poses("Grid", 7, 0);
  for row in cards.chunks(3) {
    assert!(row.iter().all(|pose| close(pose.y, row[0].y)), "{row:?}");
    assert!(row.windows(2).all(|pair| pair[1].x > pair[0].x), "{row:?}");
  }
  assert!(cards[3].y > cards[0].y && cards[6].y > cards[3].y);
  assert!(close(cards[0].x, cards[3].x) && close(cards[3].x, cards[6].x));
  // The middle row sits in the middle of the screen, the first column as
  // far left of it as the last is right.
  let middle = arrange(&example("Grid"), &ROOM, 1, 0).poses[0];
  assert!(close(cards[4].x, ROOM.center().0));
  assert!(close(cards[4].y, middle.y));
  assert!(shown_on_screen(&poses("Grid", 9, 0)));
  assert_eq!(arrange(&example("Grid"), &ROOM, 7, 0).columns, 3);

  // Two rows sit about the middle too.
  let two = poses("Grid", 4, 0);
  assert!(close(two[0].y + two[3].y, 2.0 * middle.y));
  // No card moves as the selection does.
  assert_eq!(poses("Grid", 7, 4), cards);
}

#[test]
fn a_curve_brings_its_sides_forward_turned_to_the_middle() {
  let cards = poses("Curve", 6, 0);
  let (left, middle, right) = (cards[3], cards[4], cards[5]);
  assert!(close(middle.x, ROOM.center().0));
  assert!(left.z > middle.z && close(left.z, right.z));
  assert!(left.rot_y > 0.0 && close(left.rot_y, -right.rot_y));
  assert!(middle.rot_y.abs() < 1e-3);
  assert!(cards.iter().all(|pose| pose.bend > 0.0));
  assert!(layout("Curve").bends());
  assert!(shown_on_screen(&cards));
}

#[test]
fn a_carousel_turns_its_ring_to_the_selected_card() {
  let cards = poses("Carousel", 7, 3);
  assert!(cards[3].orbit.abs() < 1e-3 && close(cards[3].opacity, 1.0));
  assert!(close(cards[4].orbit, 55.0) && close(cards[2].orbit, -55.0));
  assert!(cards[4].opacity > 0.9, "its neighbours face you");
  // Those round the back are gone.
  assert!(cards[0].opacity < 1e-3 && cards[6].opacity < 1e-3);
  assert!(cards.iter().all(|pose| pose.bend < 0.0));
  assert!(layout("Carousel").follow_selection);
}

#[test]
fn a_coverflow_turns_its_sides_toward_the_middle() {
  let cards = poses("Coverflow", 15, 7);
  let front = cards[7];
  assert!(close(front.x, ROOM.center().0) && front.rot_y.abs() < 1e-3);
  for side in [6, 8] {
    assert!(cards[side].z < front.z, "{side} goes back");
  }
  assert!(cards[8].rot_y < 0.0 && close(cards[6].rot_y, -cards[8].rot_y));
  assert!(close(
    cards[6].x - ROOM.center().0,
    ROOM.center().0 - cards[8].x
  ));
  assert!(cards[13].opacity > 0.0 && cards[14].opacity < 1e-3);
}

#[test]
fn a_stack_goes_back_fainter_and_its_past_cards_are_gone() {
  let cards = poses("Stack", 12, 3);
  let front = cards[3];
  for pair in cards[3..10].windows(2) {
    assert!(pair[1].z < pair[0].z && pair[1].y < pair[0].y);
    assert!(pair[1].opacity < pair[0].opacity);
  }
  assert!(cards[10].opacity < 1e-3, "past shown");
  for past in &cards[..3] {
    assert!(past.opacity < 1e-3 && past.z > front.z);
  }
  // No nearer than three steps.
  let far_past = poses("Stack", 12, 8)[0];
  assert!(close(far_past.z, 0.48 * ROOM.size.0));
}

#[test]
fn a_fan_keeps_its_front_card_upright_and_highest() {
  let cards = poses("Fan", 7, 3);
  let front = cards[3];
  assert!(front.roll.abs() < f32::EPSILON);
  assert!(close(front.x, ROOM.center().0));
  for (index, pose) in cards.iter().enumerate().filter(|(i, _)| *i != 3) {
    assert!(pose.y > front.y, "{index}");
    // Turned away from the middle, on its own side.
    assert_eq!(pose.roll > 0.0, index > 3, "{index}");
    assert_eq!(pose.x > front.x, index > 3, "{index}");
  }
  assert!((cards[6].roll - cards[5].roll - 4.0).abs() < 1e-3);
  assert!(shown_on_screen(&poses("Fan", 12, 0)));
}

#[test]
fn a_desk_is_the_grid_turned_and_moved_a_little() {
  let (desk, grid) = (poses("Desk", 7, 0), poses("Grid", 7, 0));
  for (card, at) in desk.iter().zip(&grid) {
    assert!(card.roll.abs() <= 5.0 + 1e-3 && card.roll != 0.0);
    // Within the wobble, and the centering, of the grid's place.
    assert!((card.x - at.x).abs() < 0.05 * ROOM.size.0);
    assert!((card.y - at.y).abs() < 0.05 * ROOM.size.1);
  }
  assert!(shown_on_screen(&poses("Desk", 9, 0)));
}

#[test]
fn layout_rules_put_a_column_on_the_second_monitor_and_a_row_for_few() {
  let cards = under("### Layout rules\n");
  let on_monitor = |number, workspaces| {
    let screen = OverviewScreen {
      number,
      ..OverviewScreen::default()
    };
    cards.for_screen(&screen, workspaces)
  };

  let column = on_monitor(1, 9);
  let poses = arrange(&column, &ROOM, 3, 0).poses;
  assert!(close(poses[0].x, poses[2].x) && poses[2].y > poses[0].y);
  assert!(shown_on_screen(&arrange(&column, &ROOM, 4, 0).poses));
  assert_eq!(arrange(&column, &ROOM, 3, 0).columns, 1);

  let row = arrange(&on_monitor(0, 3), &ROOM, 3, 0).poses;
  assert!(close(row[0].y, row[2].y) && row[2].x > row[0].x);
  assert!(close(row[1].x, ROOM.center().0));
  assert_eq!(on_monitor(0, 5).layout, OverviewLayout::grid());
}

#[test]
fn the_timing_examples_give_each_stage_its_own() {
  use crate::overview::style::{OverviewEasing, OverviewEasingPreset};

  let cards = under("### Duration\n");
  assert_eq!(
    cards.transition_timing(true),
    (200, OverviewEasing::Preset(OverviewEasingPreset::Snappy))
  );
  assert_eq!(cards.transition_timing(false).0, 380);
  assert!(matches!(cards.move_timing().1, OverviewEasing::Spring(_)));

  let bouncy = under("### Easing\n").move_timing().1;
  let OverviewEasing::Spring(spring) = bouncy else {
    panic!("the easing example's moves should spring");
  };
  assert!(spring.can_overshoot());
}

#[test]
fn the_windows_example_gives_them_a_badge() {
  use crate::overview::style::OverviewBadgePosition;

  let windows = under("### Windows\n").windows;
  assert!((windows.clamped_gap() - 6.0).abs() < f32::EPSILON);
  assert_eq!(windows.clamped_corner_radius(), Some(10.0));
  assert!(windows.icons && windows.titles);
  assert_eq!(windows.badge_position, OverviewBadgePosition::Middle);
}

#[test]
fn the_expose_example_spreads_a_large_card_under_a_strip() {
  use crate::overview::style::OverviewExposeCards;

  let cards = under("### Exposé\n");
  assert!(cards.windows.expose.is_on());
  assert_eq!(cards.windows.expose.cards, OverviewExposeCards::Selected);

  let poses = arrange(&cards, &ROOM, 7, 3).poses;
  assert!(shown_on_screen(&poses));
  let front = poses[3];
  assert!(close(front.x, ROOM.center().0));
  for (index, pose) in poses.iter().enumerate().filter(|(i, _)| *i != 3) {
    assert!(pose.scale < 0.25 * front.scale, "{index}");
    assert!(close(pose.y, poses[0].y), "{index}");
    let card = ROOM.card.1 / 2.0;
    assert!(
      pose.y + pose.scale * card < front.y - front.scale * card,
      "{index} is over the large card"
    );
  }
  assert!(poses.windows(2).all(|pair| pair[1].x > pair[0].x));
}
