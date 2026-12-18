//! A window's badge on a card: its app's icon and its title on a rounded
//! plate, drawn into a picture every copy of the window shows.

use windows::Win32::Foundation::HWND;

use super::layout::Area;
use crate::{
  platform_impl::painting::Painting,
  surface::Surface,
  text::{draw_text, text_width, Align, Fonts},
  window_icons::draw_window_icon,
  Color, OverviewBadgePosition, Rect,
};

/// Posted to a screen's window as a window's icon arrives, with the
/// window's handle as `wparam`.
pub(super) const WM_WINDOW_ICON: u32 =
  windows::Win32::UI::WindowsAndMessaging::WM_APP + 9;

/// How badges look on a screen's cards. Lengths are screen pixels on the
/// card.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BadgeLook {
  pub size: f32,
  pub icons: bool,
  pub titles: bool,
  pub position: OverviewBadgePosition,
  pub fill: Color,
  pub text: Color,

  /// Told as a window's icon arrives, as `WM_WINDOW_ICON`.
  pub notify: isize,
}

/// Where a badge's parts go, in its own pixels.
#[derive(Debug, PartialEq)]
struct BadgeParts {
  size: (i32, i32),
  icon: Option<Rect>,
  text: Option<Rect>,
}

/// A badge `size` high with an icon if `icon`, and text `text_width` wide
/// if given, cut to `max_width`; `None` if nothing fits.
#[allow(clippy::cast_possible_truncation)]
fn parts(
  size: f32,
  icon: bool,
  text_width: Option<i32>,
  max_width: i32,
) -> Option<BadgeParts> {
  let height = size.round().max(1.0) as i32;
  let pad = (size * 0.2).round() as i32;
  let icon_side = (size * 0.64).round() as i32;
  let space = (size * 0.25).round() as i32;

  let mut x = pad;
  let icon = icon.then(|| {
    let rect =
      Rect::from_xy(x, (height - icon_side) / 2, icon_side, icon_side);
    x += icon_side;
    rect
  });
  let text = text_width.and_then(|width| {
    let left = if icon.is_some() { x + space } else { x };
    let room = max_width - left - pad;
    (room > 0 && width > 0).then(|| {
      let rect = Rect::from_xy(left, 0, width.min(room), height);
      x = left + rect.width();
      rect
    })
  });
  let width = x + pad;
  (width <= max_width && (icon.is_some() || text.is_some())).then_some(
    BadgeParts {
      size: (width, height),
      icon,
      text,
    },
  )
}

/// Where a badge of `badge` size goes on a window of `window` size, both
/// in the same pixels, `margin` from its edge.
pub(super) fn badge_place(
  position: OverviewBadgePosition,
  window: (f32, f32),
  badge: (f32, f32),
  margin: f32,
) -> (f32, f32) {
  let x = (window.0 - badge.0) / 2.0;
  let y = match position {
    OverviewBadgePosition::Top => margin,
    OverviewBadgePosition::Middle => (window.1 - badge.1) / 2.0,
    OverviewBadgePosition::Bottom => window.1 - badge.1 - margin,
  };
  (x, y)
}

/// What a badge shows, to redraw it only when that changes.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
  hwnd: isize,
  title: String,
  look: BadgeLook,
  max_width: i32,
}

/// A window's badge picture.
pub(super) struct Badge {
  painting: Painting,
  shown: Option<Shown>,
}

impl Badge {
  pub fn new() -> crate::Result<Self> {
    Ok(Self {
      painting: Painting::create()?,
      shown: None,
    })
  }

  pub fn painting(&self) -> &Painting {
    &self.painting
  }

  /// Draws window `hwnd`'s badge, at most `max_width` wide, unless it
  /// shows that already. Returns its size in pixels, `None` if it has
  /// nothing to show.
  pub fn draw(
    &mut self,
    fonts: &mut Fonts,
    hwnd: isize,
    title: &str,
    look: &BadgeLook,
    max_width: i32,
  ) -> Option<Area> {
    let wanted = Shown {
      hwnd,
      title: title.to_string(),
      look: look.clone(),
      max_width,
    };
    if self.shown.as_ref() != Some(&wanted) {
      self.shown = None;
      self.paint(fonts, &wanted)?;
      self.shown = Some(wanted);
    }
    let (width, height) = self.painting.size();
    #[allow(clippy::cast_precision_loss)]
    Some((0.0, 0.0, width as f32, height as f32))
  }

  /// Draws it again as it last showed, for its window's icon that just
  /// arrived.
  pub fn redraw(&mut self, fonts: &mut Fonts) {
    if let Some(shown) = self.shown.take() {
      if self.paint(fonts, &shown).is_some() {
        self.shown = Some(shown);
      }
    }
  }

  fn paint(&mut self, fonts: &mut Fonts, shown: &Shown) -> Option<()> {
    let look = &shown.look;
    let font = fonts.get(look.size * 0.42, false);
    let title = (look.titles && !shown.title.is_empty())
      .then(|| text_width(&font, &shown.title));
    let parts = parts(look.size, look.icons, title, shown.max_width)?;

    let (width, height) = parts.size;
    let mut surface = Surface::new(width, height)?;
    surface.canvas().fill_rounded_rect(
      &Rect::from_xy(0, 0, width, height),
      height / 2,
      look.fill,
    );
    if let Some(icon) = &parts.icon {
      draw_window_icon(
        &mut surface,
        shown.hwnd,
        icon,
        1.0,
        (HWND(look.notify), WM_WINDOW_ICON),
      );
    }
    if let Some(text) = &parts.text {
      draw_text(
        &mut surface,
        &font,
        &shown.title,
        text,
        look.text,
        Align::Left,
      );
    }

    let pixels = surface.pixels().to_vec();
    self
      .painting
      .draw(width, height, pixels)
      .inspect_err(|err| tracing::warn!("Failed to draw a badge: {err}"))
      .ok()
  }
}

#[cfg(test)]
mod tests {
  use super::{badge_place, parts};
  use crate::{OverviewBadgePosition, Rect};

  #[test]
  fn a_badge_holds_its_icon_then_its_title() {
    let badge = parts(40.0, true, Some(100), 1000).expect("it fits");
    // Padding 8, icon 26, space 10, text 100, padding 8.
    assert_eq!(badge.size, (152, 40));
    assert_eq!(badge.icon, Some(Rect::from_xy(8, 7, 26, 26)));
    assert_eq!(badge.text, Some(Rect::from_xy(44, 0, 100, 40)));
  }

  #[test]
  fn a_long_title_is_cut_to_its_window() {
    let badge = parts(40.0, true, Some(500), 120).expect("it fits");
    assert_eq!(badge.size.0, 120);
    assert_eq!(badge.text.map(|text| text.width()), Some(68));
  }

  #[test]
  fn a_badge_too_wide_for_its_window_is_left_out() {
    assert_eq!(parts(40.0, true, None, 30), None);
    assert_eq!(parts(40.0, false, None, 1000), None);
    assert!(parts(40.0, false, Some(50), 1000).is_some());
  }

  #[test]
  fn a_badge_goes_across_its_windows_middle() {
    use OverviewBadgePosition::{Bottom, Middle, Top};
    let (window, badge) = ((400.0, 300.0), (100.0, 40.0));
    assert_eq!(badge_place(Top, window, badge, 10.0), (150.0, 10.0));
    assert_eq!(badge_place(Middle, window, badge, 10.0), (150.0, 130.0));
    assert_eq!(badge_place(Bottom, window, badge, 10.0), (150.0, 250.0));
  }
}
