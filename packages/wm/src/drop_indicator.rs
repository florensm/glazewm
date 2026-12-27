//! Highlight of where a dragged window will land, shown while it's
//! dragged.

use anyhow::Context;
use wm_common::{ActiveDragOperation, BorderColorSource};
use wm_platform::{
  NativeDropIndicator, NativeStackTabBar, Point, Rect, HWND,
};

use crate::{
  animation::engine::drop_indicator_motion,
  commands::general::corner_scale,
  layout::window_drop::{
    dragged_tile, stack_drop, stack_rect_after, window_drop,
  },
  models::{WindowContainer, Workspace},
  traits::{CommonGetters, PositionGetters, WindowGetters},
  user_config::UserConfig,
  window_overlays::WindowOverlays,
  wm_state::WmState,
};

/// Shows where `window` lands if dropped now, or hides the indicator when
/// it would not land anywhere in the tiling layout.
pub fn sync_drop_indicator(
  window: &WindowContainer,
  state: &mut WmState,
  config: &UserConfig,
) {
  let preview =
    drop_preview(window, state, config).unwrap_or_else(|err| {
      tracing::warn!("Failed to get drop target: {err:?}");
      None
    });

  let Some((rect, viewport)) = preview else {
    hide_drop_indicator(state);
    return;
  };

  // Styled once per drag rather than on every move, since resolving a
  // color from a palette file reads the file.
  let is_revealing = !state
    .drop_indicator
    .as_ref()
    .is_some_and(NativeDropIndicator::is_visible);

  if is_revealing {
    let style = indicator_style(window, config);

    match &mut state.drop_indicator {
      Some(indicator) => indicator.set_style(&style),
      None => match NativeDropIndicator::create(&viewport, &style) {
        Ok(indicator) => state.drop_indicator = Some(indicator),
        Err(err) => {
          tracing::warn!("Failed to create drop indicator: {err}");
          return;
        }
      },
    }
  }

  let chrome = chrome_of(window, state);
  if let Some(indicator) = &mut state.drop_indicator {
    indicator.show(&rect, &viewport, window.native().hwnd(), &chrome);
  }
}

/// The windows the WM keeps next to `window`: its overlays and, in a
/// stack, the tab bar.
fn chrome_of(window: &WindowContainer, state: &WmState) -> Vec<HWND> {
  let overlays = state.window_overlays.get(&window.id());
  let tab_bar = window
    .parent()
    .and_then(|parent| state.tab_bars.get(&parent.id()));

  overlays
    .into_iter()
    .flat_map(WindowOverlays::hwnds)
    .chain(tab_bar.map(NativeStackTabBar::hwnd))
    .collect()
}

/// How the indicator looks and moves while `window` is dragged.
fn indicator_style(
  window: &WindowContainer,
  config: &UserConfig,
) -> wm_platform::DropIndicatorStyle {
  let effects = &config.value.window_effects;
  let options = &effects.drop_indicator;
  let color = options
    .color
    .as_ref()
    .or(config.value.window_behavior.drop_indicator.color.as_ref())
    .unwrap_or(&effects.focused_window.border.color)
    .resolve();
  let border = &options.border;

  wm_platform::DropIndicatorStyle {
    color,
    border_color: border
      .color
      .as_ref()
      .map_or(color, BorderColorSource::resolve),
    border_width: if border.enabled {
      border.width.to_px(0, None).max(0)
    } else {
      0
    },
    corner_radius: effects
      .focused_window
      .window_corner_radius_px(corner_scale(window)),
    blur: options.blur,
    motion: drop_indicator_motion(&config.value.animations.drop_indicator),
  }
}

/// Hides the drop indicator, e.g. once the drag has ended.
pub fn hide_drop_indicator(state: &mut WmState) {
  if let Some(indicator) = &mut state.drop_indicator {
    indicator.hide();
  }
}

/// Where `window` lands if dropped now, and the rect of the monitor that
/// is on.
fn drop_preview(
  window: &WindowContainer,
  state: &WmState,
  config: &UserConfig,
) -> anyhow::Result<Option<(Rect, Rect)>> {
  if !config.value.window_behavior.drop_indicator.enabled {
    return Ok(None);
  }

  let cursor = state.dispatcher.cursor_position()?;
  let Some((rect, workspace)) = landing_rect(window, &cursor, state)?
  else {
    return Ok(None);
  };

  let viewport = workspace.monitor().context("No monitor.")?.to_rect()?;
  Ok(rect.intersection(&viewport).map(|rect| (rect, viewport)))
}

/// Rect that `window`, being dragged, gets if dropped with the mouse at
/// `cursor`, or that of the stack it joins, and the workspace it is on.
///
/// Returns `None` if it doesn't go into the tiling layout there.
pub fn landing_rect(
  window: &WindowContainer,
  cursor: &Point,
  state: &WmState,
) -> anyhow::Result<Option<(Rect, Workspace)>> {
  let WindowContainer::NonTilingWindow(window) = window else {
    return Ok(None);
  };

  let Some(drag) = window.active_drag() else {
    return Ok(None);
  };

  if !matches!(drag.operation, Some(ActiveDragOperation::Move)) {
    return Ok(None);
  }

  // In the drop's own order: a tab bar takes any dragged window, and only
  // a window floated for the drag goes back into tiling.
  let tile = dragged_tile(window);
  if let Some(stack) = stack_drop(window, cursor, state) {
    let workspace = stack.workspace().context("No workspace.")?;
    return Ok(Some((stack_rect_after(&stack, &tile)?, workspace)));
  }

  if drag.is_from_floating {
    return Ok(None);
  }

  window_drop(window, cursor, state)?
    .map(|drop| Ok((drop.landing_rect(&tile)?, drop.workspace)))
    .transpose()
}

#[cfg(test)]
mod tests {
  use wm_common::ParsedConfig;
  use wm_platform::DropIndicatorStyle;

  use super::*;
  use crate::models::TilingWindow;

  /// The indicator's style with `look` set under `window_effects` and
  /// `behavior` under `window_behavior`, where the focused window's border
  /// is `#000001`.
  fn style(look: &str, behavior: &str) -> DropIndicatorStyle {
    let config: ParsedConfig = serde_yaml::from_str(&format!(
      "
window_effects:
  focused_window:
    border: {{ color: '#000001' }}
  drop_indicator: {{ {look} }}
window_behavior:
  drop_indicator: {{ {behavior} }}
"
    ))
    .expect("config should parse");

    let window = TilingWindow::mock().call();
    indicator_style(&window.into(), &UserConfig::from_parsed(config))
  }

  /// The fill takes the focused window's border color, and the border the
  /// fill's, unless they are set.
  #[test]
  fn unset_colors_take_the_next_one() {
    let colors = |look, behavior| {
      let style = style(look, behavior);
      (style.color.b, style.border_color.b)
    };

    assert_eq!(colors("", ""), (1, 1));
    assert_eq!(colors("color: '#000003'", ""), (3, 3));
    assert_eq!(colors("border: { color: '#000004' }", ""), (1, 4));

    let former = "color: '#000002'";
    assert_eq!(colors("", former), (2, 2), "set in its former place");
    assert_eq!(colors("color: '#000003'", former), (3, 3));
  }

  #[test]
  fn a_border_turned_off_has_no_width() {
    let width = |border: &str| {
      let style = style(&format!("border: {{ {border} }}"), "");
      assert!(style.blur, "left as it was");
      style.border_width
    };

    assert_eq!(width(""), 2);
    assert_eq!(width("width: '5px'"), 5);
    assert_eq!(width("width: '-5px'"), 0);
    assert_eq!(width("enabled: false, width: '5px'"), 0);
  }
}
