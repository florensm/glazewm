use serde::{Deserialize, Serialize};

use crate::{Direction, LengthValue, Point, RectDelta};

#[derive(Debug, Deserialize, Clone, Serialize, Eq, PartialEq)]
pub enum Corner {
  TopLeft,
  TopRight,
  BottomLeft,
  BottomRight,
}

#[derive(Debug, Default, Deserialize, Clone, Serialize, Eq, PartialEq)]
pub struct Rect {
  /// X-coordinate of the left edge of the rectangle.
  pub left: i32,

  /// Y-coordinate of the top edge of the rectangle.
  pub top: i32,

  /// X-coordinate of the right edge of the rectangle.
  pub right: i32,

  /// Y-coordinate of the bottom edge of the rectangle.
  pub bottom: i32,
}

impl Rect {
  /// Creates a new `Rect` instance from the coordinates of its left, top,
  /// right, and bottom edges.
  #[must_use]
  pub fn from_ltrb(left: i32, top: i32, right: i32, bottom: i32) -> Self {
    Self {
      left,
      top,
      right,
      bottom,
    }
  }

  /// Creates a new `Rect` instance from its X/Y coordinates and size.
  #[must_use]
  pub fn from_xy(x: i32, y: i32, width: i32, height: i32) -> Self {
    Self {
      left: x,
      top: y,
      right: x + width,
      bottom: y + height,
    }
  }

  #[must_use]
  pub fn x(&self) -> i32 {
    self.left
  }

  #[must_use]
  pub fn y(&self) -> i32 {
    self.top
  }

  #[must_use]
  pub fn width(&self) -> i32 {
    self.right - self.left
  }

  #[must_use]
  pub fn height(&self) -> i32 {
    self.bottom - self.top
  }

  #[must_use]
  pub fn translate_to_coordinates(&self, x: i32, y: i32) -> Self {
    Self::from_xy(x, y, self.width(), self.height())
  }

  #[must_use]
  pub fn translate_to_center(&self, outer_rect: &Rect) -> Self {
    Self::translate_to_coordinates(
      self,
      outer_rect.left + (outer_rect.width() / 2) - (self.width() / 2),
      outer_rect.top + (outer_rect.height() / 2) - (self.height() / 2),
    )
  }

  #[must_use]
  pub fn translate_in_direction(
    &self,
    direction: &Direction,
    distance: i32,
  ) -> Rect {
    let (delta_x, delta_y) = match direction {
      Direction::Up => (0, -distance),
      Direction::Down => (0, distance),
      Direction::Left => (-distance, 0),
      Direction::Right => (distance, 0),
    };

    Self::from_xy(
      self.x() + delta_x,
      self.y() + delta_y,
      self.width(),
      self.height(),
    )
  }

  /// Returns a new `Rect` that is clamped within the bounds of the given
  /// outer rectangle. Attempts to preserve the width and height of the
  /// original rectangle.
  #[must_use]
  pub fn clamp(&self, outer_rect: &Rect) -> Self {
    Self::from_xy(
      self.left.max(outer_rect.left),
      self.top.max(outer_rect.top),
      self.width().min(outer_rect.width()),
      self.height().min(outer_rect.height()),
    )
  }

  #[must_use]
  pub fn clamp_size(&self, width: i32, height: i32) -> Self {
    Self::from_xy(
      self.x(),
      self.y(),
      self.width().min(width),
      self.height().min(height),
    )
  }

  #[must_use]
  pub fn center_point(&self) -> Point {
    Point {
      x: self.left + (self.width() / 2),
      y: self.top + (self.height() / 2),
    }
  }

  #[must_use]
  pub fn corner(&self, corner: &Corner) -> Point {
    match corner {
      Corner::TopLeft => Point {
        x: self.left,
        y: self.top,
      },
      Corner::TopRight => Point {
        x: self.right,
        y: self.top,
      },
      Corner::BottomLeft => Point {
        x: self.left,
        y: self.bottom,
      },
      Corner::BottomRight => Point {
        x: self.right,
        y: self.bottom,
      },
    }
  }

  /// Gets the delta between this rect and another rect.
  #[must_use]
  pub fn delta(&self, other: &Rect) -> RectDelta {
    RectDelta {
      left: LengthValue::from_px(other.left - self.left),
      top: LengthValue::from_px(other.top - self.top),
      right: LengthValue::from_px(self.right - other.right),
      bottom: LengthValue::from_px(self.bottom - other.bottom),
    }
  }

  #[must_use]
  pub fn apply_delta(
    &self,
    delta: &RectDelta,
    scale_factor: Option<f32>,
  ) -> Self {
    Self::from_ltrb(
      self.left - delta.left.to_px(self.width(), scale_factor),
      self.top - delta.top.to_px(self.height(), scale_factor),
      self.right + delta.right.to_px(self.width(), scale_factor),
      self.bottom + delta.bottom.to_px(self.height(), scale_factor),
    )
  }

  // Gets the amount of overlap between the x-coordinates of the two rects.
  #[must_use]
  pub fn x_overlap(&self, other: &Rect) -> i32 {
    self.right.min(other.right) - self.x().max(other.x())
  }

  // Gets the amount of overlap between the y-coordinates of the two rects.
  #[must_use]
  pub fn y_overlap(&self, other: &Rect) -> i32 {
    self.bottom.min(other.bottom) - self.y().max(other.y())
  }

  /// Gets the intersection area of this rect and another rect.
  #[must_use]
  pub fn intersection_area(&self, other: &Rect) -> i32 {
    let x_overlap = self.x_overlap(other);
    let y_overlap = self.y_overlap(other);

    if x_overlap > 0 && y_overlap > 0 {
      x_overlap * y_overlap
    } else {
      0
    }
  }

  /// Gets the overlap of this rect and another rect, if they overlap.
  #[must_use]
  pub fn intersection(&self, other: &Rect) -> Option<Self> {
    let left = self.left.max(other.left);
    let top = self.top.max(other.top);
    let right = self.right.min(other.right);
    let bottom = self.bottom.min(other.bottom);

    (left < right && top < bottom)
      .then(|| Self::from_ltrb(left, top, right, bottom))
  }

  /// Scales this rect by `scale` towards (or away from) the point at `x`,
  /// `y`, which stays in place.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  #[must_use]
  pub fn scale_about(&self, x: i32, y: i32, scale: f32) -> Self {
    let scaled = |edge: i32, origin: i32| {
      origin + ((edge - origin) as f32 * scale).round() as i32
    };

    Self::from_ltrb(
      scaled(self.left, x),
      scaled(self.top, y),
      scaled(self.right, x),
      scaled(self.bottom, y),
    )
  }

  #[must_use]
  pub fn contains_point(&self, point: &Point) -> bool {
    let is_in_x = point.x >= self.left && point.x <= self.right;
    let is_in_y = point.y >= self.top && point.y <= self.bottom;
    is_in_x && is_in_y
  }

  /// Gets whether this rect fully encloses another rect.
  #[must_use]
  pub fn contains_rect(&self, other: &Rect) -> bool {
    self.left <= other.left
      && self.top <= other.top
      && self.right >= other.right
      && self.bottom >= other.bottom
  }

  /// Creates a new rect that is inset by the given amount of pixels on all
  /// sides.
  ///
  /// The `inset_px` can be a positive number to create a smaller rect
  /// (inset), or a negative number to create a larger rect (outset).
  #[must_use]
  pub fn inset(&self, inset_px: i32) -> Self {
    Self::from_ltrb(
      self.left + inset_px,
      self.top + inset_px,
      self.right - inset_px,
      self.bottom - inset_px,
    )
  }

  /// Distance from `point` to the closest point of the rect, which is 0
  /// within it.
  #[must_use]
  pub fn distance_to_point(&self, point: &Point) -> f32 {
    let dx = (self.left - point.x).max(point.x - self.right).max(0);
    let dy = (self.top - point.y).max(point.y - self.bottom).max(0);

    #[allow(clippy::cast_precision_loss)]
    (dx as f32).hypot(dy as f32)
  }

  /// Returns the union of this rect and another rect.
  ///
  /// The union is the smallest rect that contains both rects, taking the
  /// minimum left/top and maximum right/bottom coordinates.
  #[must_use]
  pub fn union(&self, other: &Rect) -> Self {
    Self::from_ltrb(
      self.left.min(other.left),
      self.top.min(other.top),
      self.right.max(other.right),
      self.bottom.max(other.bottom),
    )
  }

  /// Interpolates between this rectangle and another rectangle.
  ///
  /// `progress` should be a value between 0.0 (this rect) and 1.0 (other
  /// rect).
  ///
  /// Each edge moves by its own travel, rounded once, so edges that travel
  /// equally stay exactly as far apart: neighbours keep a fixed gap and a
  /// pure move keeps its size on every frame. Rounding position and size
  /// separately let a gap flicker by a pixel.
  #[allow(clippy::cast_possible_truncation)]
  #[must_use]
  pub fn interpolate(&self, other: &Rect, progress: f32) -> Rect {
    let progress = f64::from(progress);
    let edge = |from: i32, to: i32| {
      from + (f64::from(to - from) * progress).round() as i32
    };

    Rect::from_ltrb(
      edge(self.left, other.left),
      edge(self.top, other.top),
      edge(self.right, other.right),
      edge(self.bottom, other.bottom),
    )
  }
}

impl From<windows::Win32::Foundation::RECT> for Rect {
  fn from(rect: windows::Win32::Foundation::RECT) -> Self {
    Self::from_ltrb(rect.left, rect.top, rect.right, rect.bottom)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn intersection() {
    let rect = Rect::from_ltrb(0, 0, 100, 100);

    assert_eq!(
      rect.intersection(&Rect::from_ltrb(50, -20, 300, 40)),
      Some(Rect::from_ltrb(50, 0, 100, 40))
    );
    assert_eq!(
      rect.intersection(&Rect::from_ltrb(100, 0, 200, 100)),
      None
    );
  }

  #[test]
  fn distance_to_point_is_from_the_closest_edge() {
    let rect = Rect::from_ltrb(100, 100, 300, 200);
    let distance = |x, y| rect.distance_to_point(&Point { x, y });

    assert!(distance(110, 190) < f32::EPSILON);
    assert!((distance(90, 150) - 10.).abs() < f32::EPSILON);
    assert!((distance(303, 204) - 5.).abs() < f32::EPSILON);
  }

  #[test]
  fn scale_about() {
    let rect = Rect::from_ltrb(100, 100, 300, 200);

    assert_eq!(
      rect.scale_about(100, 100, 0.5),
      Rect::from_ltrb(100, 100, 200, 150)
    );
    assert_eq!(
      rect.scale_about(200, 150, 0.5),
      Rect::from_ltrb(150, 125, 250, 175)
    );
  }

  #[test]
  fn intersection_area() {
    // Full overlap.
    let r1 = Rect::from_xy(0, 0, 100, 100);
    let r2 = Rect::from_xy(0, 0, 100, 100);
    assert_eq!(r1.intersection_area(&r2), 10000); // 100 * 100

    // Partial overlap.
    let r1 = Rect::from_xy(0, 0, 100, 100);
    let r2 = Rect::from_xy(50, 50, 100, 100);
    assert_eq!(r1.intersection_area(&r2), 2500); // 50 * 50

    // No overlap.
    let r1 = Rect::from_xy(0, 0, 100, 100);
    let r2 = Rect::from_xy(200, 200, 100, 100);
    assert_eq!(r1.intersection_area(&r2), 0);

    // No overlap (edges touching).
    let r1 = Rect::from_xy(0, 0, 100, 100);
    let r2 = Rect::from_xy(100, 0, 100, 100);
    assert_eq!(r1.intersection_area(&r2), 0);
  }

  /// Progress steps from 0 to 1 inclusive, 1/1000 apart.
  #[allow(clippy::cast_precision_loss)]
  fn progress_steps() -> impl Iterator<Item = f32> {
    (0..=1000).map(|step| step as f32 / 1000.0)
  }

  #[test]
  fn interpolate_hits_both_ends_exactly() {
    let start = Rect::from_ltrb(-37, 13, 411, 289);
    let end = Rect::from_ltrb(1903, -7, 2561, 1077);

    assert_eq!(start.interpolate(&end, 0.0), start);
    assert_eq!(start.interpolate(&end, 1.0), end);
  }

  #[test]
  fn interpolate_keeps_a_fixed_gap_between_neighbours() {
    // Three tiles 10 px apart whose middle one shrinks as the last grows:
    // rounding x and width apart drew the gaps 10 or 11 px wide.
    let gap = 10;
    let tiles = [
      (
        Rect::from_ltrb(0, 0, 100, 500),
        Rect::from_ltrb(0, 0, 150, 500),
      ),
      (
        Rect::from_ltrb(100 + gap, 0, 300, 500),
        Rect::from_ltrb(150 + gap, 0, 250, 500),
      ),
      (
        Rect::from_ltrb(300 + gap, 0, 500, 500),
        Rect::from_ltrb(250 + gap, 0, 500, 500),
      ),
    ];

    for progress in progress_steps() {
      let drawn = tiles
        .iter()
        .map(|(start, end)| start.interpolate(end, progress))
        .collect::<Vec<_>>();

      for pair in drawn.windows(2) {
        assert_eq!(pair[1].left - pair[0].right, gap, "at {progress}");
      }
    }
  }

  #[test]
  fn interpolate_keeps_shared_edges_shared() {
    let top = (
      Rect::from_ltrb(0, 0, 640, 333),
      Rect::from_ltrb(0, 0, 640, 517),
    );
    let bottom = (
      Rect::from_ltrb(0, 333, 640, 1000),
      Rect::from_ltrb(0, 517, 640, 1000),
    );

    for progress in progress_steps() {
      assert_eq!(
        top.0.interpolate(&top.1, progress).bottom,
        bottom.0.interpolate(&bottom.1, progress).top,
        "at {progress}"
      );
    }
  }

  #[test]
  fn interpolate_keeps_a_moved_rect_its_size() {
    let start = Rect::from_xy(13, 7, 333, 211);
    let end = Rect::from_xy(1001, -390, 333, 211);

    for progress in progress_steps() {
      let drawn = start.interpolate(&end, progress);
      assert_eq!((drawn.width(), drawn.height()), (333, 211));
    }
  }
}
