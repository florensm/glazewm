//! Dragging a window from its card onto another, or elsewhere on its own.

use std::rc::Rc;

use windows::{
  Foundation::Numerics::Vector3,
  Win32::{
    Foundation::HWND,
    UI::{
      Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
      WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG},
    },
  },
  UI::Composition::{ContainerVisual, SpriteVisual},
};

use super::{captures::Feed, motion::size, picking::Selection, Overview};
use crate::{
  platform_impl::composition::with_composition_thread, OverviewAction,
};

/// How opaque the dragged window is.
const GHOST_OPACITY: f32 = 0.9;

/// Where the left button went down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Press {
  /// The screen's index, and the point on it in its pixels.
  pub screen: usize,
  pub point: (f32, f32),

  /// The card and window under it, which a drag carries.
  pub window: Option<(usize, isize)>,
}

/// A window being dragged.
pub(super) struct Drag {
  hwnd: isize,
  ghost: Ghost,

  /// Where the cursor holds the ghost, from its top-left.
  grab: (f32, f32),
}

/// The dragged window's copy following the cursor, over the cards of the
/// screen it is on.
struct Ghost {
  sprite: SpriteVisual,
  parent: ContainerVisual,
  _feed: Rc<Feed>,
}

impl Ghost {
  fn create(
    feed: Rc<Feed>,
    parent: &ContainerVisual,
    (width, height): (f32, f32),
  ) -> crate::Result<Self> {
    let brush = feed.brush().clone();
    let sprite = with_composition_thread(move |compositor, _| {
      let sprite = compositor.CreateSpriteVisual()?;
      sprite.SetBrush(&brush)?;
      sprite.SetSize(size(width, height))?;
      sprite.SetOpacity(GHOST_OPACITY)?;
      Ok(sprite)
    })?;
    parent.Children()?.InsertAtTop(&sprite)?;

    Ok(Self {
      sprite,
      parent: parent.clone(),
      _feed: feed,
    })
  }

  /// Moves it to `parent`, if not there yet, with its top-left at `at`.
  fn place(
    &mut self,
    parent: &ContainerVisual,
    at: (f32, f32),
  ) -> crate::Result<()> {
    if self.parent != *parent {
      self.parent.Children()?.Remove(&self.sprite)?;
      parent.Children()?.InsertAtTop(&self.sprite)?;
      self.parent = parent.clone();
    }
    self.sprite.SetOffset(Vector3 {
      X: at.0,
      Y: at.1,
      Z: 0.0,
    })?;
    Ok(())
  }
}

impl Drop for Ghost {
  fn drop(&mut self) {
    if let Ok(children) = self.parent.Children() {
      let _ = children.Remove(&self.sprite);
    }
  }
}

impl Overview {
  /// Takes in the left button going down at `point` on screen window
  /// `hwnd`, its `screen`-th.
  pub(super) fn on_press(
    &mut self,
    hwnd: HWND,
    screen: usize,
    point: (f32, f32),
  ) {
    let window = self.screens.get(screen).and_then(|on| {
      let card = on.card_at(point)?;
      Some((card, on.window_at(card, point)?))
    });
    self.press = Some(Press {
      screen,
      point,
      window,
    });
    // Moves and the release reach this window, wherever the cursor goes.
    // SAFETY: `hwnd` is a screen's window, on this thread.
    unsafe {
      SetCapture(hwnd);
    }
  }

  /// Takes in the cursor at `point` on screen `screen`, the left button
  /// held: drags the pressed window once it moved far enough. Returns
  /// whether it is dragged.
  pub(super) fn on_drag_move(
    &mut self,
    screen: usize,
    point: (f32, f32),
  ) -> bool {
    if self.drag.is_none() && !self.start_drag(point) {
      return false;
    }

    let parent = self.screens.get(screen).map(|s| s.chrome().clone());
    if let (Some(drag), Some(parent)) = (&mut self.drag, parent) {
      let at = (point.0 - drag.grab.0, point.1 - drag.grab.1);
      if let Err(err) = drag.ghost.place(&parent, at) {
        tracing::debug!("Failed to move the dragged window: {err}");
      }
    }

    // The card it would land on is ringed.
    let target = self.screens.get(screen).and_then(|s| s.card_at(point));
    if let Some(workspace) =
      target.and_then(|card| self.workspace_name(screen, card))
    {
      self.select(
        Selection {
          screen,
          workspace,
          window: None,
        },
        false,
      );
    }
    true
  }

  /// Starts dragging the pressed window, once the cursor at `point` on
  /// the pressed screen moved past the system's drag distance. Returns
  /// whether it did.
  fn start_drag(&mut self, point: (f32, f32)) -> bool {
    let Some(Press {
      screen,
      point: pressed,
      window: Some((card, hwnd)),
    }) = self.press
    else {
      return false;
    };

    // SAFETY: Plain queries.
    #[allow(clippy::cast_precision_loss)]
    let (reach_x, reach_y) = unsafe {
      (
        GetSystemMetrics(SM_CXDRAG) as f32,
        GetSystemMetrics(SM_CYDRAG) as f32,
      )
    };
    if (point.0 - pressed.0).abs() < reach_x
      && (point.1 - pressed.1).abs() < reach_y
    {
      return false;
    }

    let Some(on) = self.screens.get(screen) else {
      return false;
    };
    let Some(((x, y, width, height), feed)) =
      on.window_on_screen(card, hwnd)
    else {
      return false;
    };
    let ghost = match Ghost::create(feed, on.chrome(), (width, height)) {
      Ok(ghost) => ghost,
      Err(err) => {
        tracing::warn!("Failed to start dragging a window: {err}");
        return false;
      }
    };

    for screen in &self.screens {
      screen.set_lifted(hwnd, true);
    }
    self.drag = Some(Drag {
      hwnd,
      ghost,
      grab: (pressed.0 - x, pressed.1 - y),
    });
    true
  }

  /// Drops the dragged window at `point` on screen `screen`: onto the
  /// card there, where it lands as its layout has it. Off every card, it
  /// stays where it was.
  pub(super) fn drop_at(&mut self, screen: usize, point: (f32, f32)) {
    let Some(drag) = self.end_drag() else {
      return;
    };

    let Some(on) = self.screens.get(screen) else {
      return;
    };
    let Some(card) = on.card_at(point) else {
      return;
    };
    let Some(frame) = &self.frame else {
      return;
    };
    let Some((monitor, workspace)) = frame
      .screens
      .get(screen)
      .and_then(|s| Some((s.id, s.workspaces.get(card)?)))
    else {
      return;
    };

    // A workspace not active yet has no layout to place it in.
    let point = (!workspace.is_new)
      .then(|| on.workspace_point(card, point))
      .flatten();
    let action = match point {
      Some(point) => OverviewAction::PlaceWindow {
        hwnd: drag.hwnd,
        workspace: workspace.name.clone(),
        monitor,
        point,
      },
      None => OverviewAction::MoveWindow {
        hwnd: drag.hwnd,
        workspace: workspace.name.clone(),
        monitor,
      },
    };
    self.send(action);
  }

  /// Lets go of the dragged window, if any, showing it whole again.
  pub(super) fn end_drag(&mut self) -> Option<Drag> {
    let drag = self.drag.take()?;
    for screen in &self.screens {
      screen.set_lifted(drag.hwnd, false);
    }
    Some(drag)
  }

  /// Lets go of the mouse capture taken on a press.
  pub(super) fn release_capture() {
    // SAFETY: Releases only this thread's capture.
    unsafe {
      let _ = ReleaseCapture();
    }
  }
}
