//! One window on a card: its live capture, where it sits on its
//! workspace, faded in as the capture's first frame lands.

use std::rc::Rc;

use windows::{
  core::h,
  Foundation::Numerics::Vector3,
  UI::Composition::{ContainerVisual, SpriteVisual},
};

use super::{captures::Feed, motion::size};
use crate::{platform_impl::composition::with_composition_thread, Rect};

/// A window's visual on a card's content.
pub(super) struct WindowVisual {
  hwnd: isize,
  sprite: SpriteVisual,
  /// Kept running while shown.
  _feed: Rc<Feed>,
  parent: ContainerVisual,
}

impl WindowVisual {
  /// A visual of `feed`, window `hwnd`'s capture, not yet added to
  /// `parent`.
  pub fn create(
    hwnd: isize,
    feed: Rc<Feed>,
    parent: &ContainerVisual,
  ) -> crate::Result<Self> {
    let (brush, ready) = (feed.brush().clone(), feed.ready().clone());
    let sprite = with_composition_thread(move |compositor, _| {
      let sprite = compositor.CreateSpriteVisual()?;
      sprite.SetBrush(&brush)?;
      let props = sprite.Properties()?;
      props.InsertScalar(h!("Alpha"), 1.0)?;

      let fade = compositor.CreateExpressionAnimationWithExpression(
        h!("f.Ready * s.Alpha"),
      )?;
      fade.SetReferenceParameter(h!("f"), &ready)?;
      fade.SetReferenceParameter(h!("s"), &props)?;
      sprite.StartAnimation(h!("Opacity"), &fade)?;
      Ok(sprite)
    })?;

    Ok(Self {
      hwnd,
      sprite,
      _feed: feed,
      parent: parent.clone(),
    })
  }

  pub fn hwnd(&self) -> isize {
    self.hwnd
  }

  /// Puts it at `rect`, in its card's content's pixels, `alpha` opaque.
  #[allow(clippy::cast_precision_loss)]
  pub fn place(&self, rect: &Rect, alpha: f32) -> crate::Result<()> {
    self.sprite.SetOffset(Vector3 {
      X: rect.x() as f32,
      Y: rect.y() as f32,
      Z: 0.0,
    })?;
    self
      .sprite
      .SetSize(size(rect.width() as f32, rect.height() as f32))?;
    self
      .sprite
      .Properties()?
      .InsertScalar(h!("Alpha"), alpha.clamp(0.0, 1.0))?;
    Ok(())
  }

  /// Adds it on top of its parent's visuals, which must not hold it.
  pub fn attach(&self) -> crate::Result<()> {
    self.parent.Children()?.InsertAtTop(&self.sprite)?;
    Ok(())
  }
}

impl Drop for WindowVisual {
  fn drop(&mut self) {
    if let Ok(children) = self.parent.Children() {
      let _ = children.Remove(&self.sprite);
    }
  }
}
