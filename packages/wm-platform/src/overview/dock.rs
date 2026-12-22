//! Where an overview draws on each monitor: over it whole, over its
//! working area, or docked in a strip along an edge of that, which the
//! windows tile beside.

use serde::{Deserialize, Serialize};

use crate::Rect;

/// What part of each monitor an overview that isn't docked covers.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewArea {
  /// The whole monitor, over app bars and the taskbar.
  #[default]
  Monitor,

  /// The working area the windows tile in, leaving app bars, the taskbar
  /// and a dock on screen.
  WorkArea,
}

/// The edge of a monitor's working area a dock runs along.
#[derive(
  Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum OverviewDockEdge {
  Left,
  #[default]
  Right,
  Top,
  Bottom,
}

/// An overview docked along an edge of each monitor's working area: it
/// stays open as you work, without the keyboard, and the windows tile in
/// the rest of the working area.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct OverviewDock {
  /// The edge it runs along.
  pub edge: OverviewDockEdge,

  /// How far it reaches in from that edge, in logical pixels, from 80 to
  /// half the working area.
  pub size: f32,
}

impl Default for OverviewDock {
  fn default() -> Self {
    Self {
      edge: OverviewDockEdge::default(),
      size: 280.0,
    }
  }
}

impl OverviewDock {
  /// How far it reaches into working area `work` of a monitor of
  /// `scale_factor`, in physical pixels: at most half of it.
  #[must_use]
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  pub fn reach(&self, work: &Rect, scale_factor: f32) -> i32 {
    let across = match self.edge {
      OverviewDockEdge::Left | OverviewDockEdge::Right => work.width(),
      OverviewDockEdge::Top | OverviewDockEdge::Bottom => work.height(),
    };
    let size = self.size.max(80.0) * scale_factor.max(0.5);
    (size.round() as i32).min(across / 2).max(0)
  }

  /// The strip it takes from working area `work` of a monitor of
  /// `scale_factor`.
  #[must_use]
  pub fn strip(&self, work: &Rect, scale_factor: f32) -> Rect {
    let reach = self.reach(work, scale_factor);
    let (left, top, right, bottom) =
      (work.left, work.top, work.right, work.bottom);

    match self.edge {
      OverviewDockEdge::Left => {
        Rect::from_ltrb(left, top, left + reach, bottom)
      }
      OverviewDockEdge::Right => {
        Rect::from_ltrb(right - reach, top, right, bottom)
      }
      OverviewDockEdge::Top => {
        Rect::from_ltrb(left, top, right, top + reach)
      }
      OverviewDockEdge::Bottom => {
        Rect::from_ltrb(left, bottom - reach, right, bottom)
      }
    }
  }

  /// What is left of working area `work` of a monitor of `scale_factor`
  /// beside it, where the windows tile.
  #[must_use]
  pub fn rest(&self, work: &Rect, scale_factor: f32) -> Rect {
    let reach = self.reach(work, scale_factor);
    let (left, top, right, bottom) =
      (work.left, work.top, work.right, work.bottom);

    match self.edge {
      OverviewDockEdge::Left => {
        Rect::from_ltrb(left + reach, top, right, bottom)
      }
      OverviewDockEdge::Right => {
        Rect::from_ltrb(left, top, right - reach, bottom)
      }
      OverviewDockEdge::Top => {
        Rect::from_ltrb(left, top + reach, right, bottom)
      }
      OverviewDockEdge::Bottom => {
        Rect::from_ltrb(left, top, right, bottom - reach)
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{OverviewDock, OverviewDockEdge};
  use crate::Rect;

  fn dock(edge: OverviewDockEdge, size: f32) -> OverviewDock {
    OverviewDock { edge, size }
  }

  #[test]
  fn the_strip_and_the_rest_split_the_working_area() {
    let work = Rect::from_ltrb(0, 40, 1920, 1080);

    for edge in [
      OverviewDockEdge::Left,
      OverviewDockEdge::Right,
      OverviewDockEdge::Top,
      OverviewDockEdge::Bottom,
    ] {
      let dock = dock(edge, 300.0);
      let (strip, rest) = (dock.strip(&work, 1.0), dock.rest(&work, 1.0));

      assert!(strip.intersection(&rest).is_none(), "{edge:?}");
      assert_eq!(
        strip.width() * strip.height() + rest.width() * rest.height(),
        work.width() * work.height(),
        "{edge:?}"
      );
    }

    let right = dock(OverviewDockEdge::Right, 300.0);
    assert_eq!(
      right.strip(&work, 1.0),
      Rect::from_ltrb(1620, 40, 1920, 1080)
    );
    assert_eq!(right.rest(&work, 1.0), Rect::from_ltrb(0, 40, 1620, 1080));
  }

  #[test]
  fn its_size_scales_with_the_monitor() {
    let work = Rect::from_ltrb(0, 0, 3840, 2160);
    let dock = dock(OverviewDockEdge::Left, 200.0);

    assert_eq!(dock.reach(&work, 1.5), 300);
  }

  #[test]
  fn it_reaches_at_most_halfway_and_at_least_80_pixels() {
    let work = Rect::from_ltrb(0, 0, 1000, 600);

    assert_eq!(dock(OverviewDockEdge::Top, 900.0).reach(&work, 1.0), 300);
    assert_eq!(dock(OverviewDockEdge::Left, 10.0).reach(&work, 1.0), 80);
  }
}
