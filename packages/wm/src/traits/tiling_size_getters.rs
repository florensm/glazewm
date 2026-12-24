use std::cell::Ref;

use ambassador::delegatable_trait;
use anyhow::Context;
use wm_common::{GapsConfig, TilingDirection};

use super::{CommonGetters, TilingDirectionGetters};
use crate::{
  layout::scrolling::column_workspace,
  models::{Container, DirectionContainer, Monitor, TilingContainer},
};

pub const MIN_TILING_SIZE: f32 = 0.01;

/// The horizontal and vertical gaps `gaps_config` puts between the windows
/// on `monitor`, in pixels.
pub fn inner_gaps_px(
  gaps_config: &GapsConfig,
  monitor: &Monitor,
) -> (i32, i32) {
  let properties = monitor.native_properties();
  let scale_factor = if gaps_config.scale_with_dpi {
    properties.scale_factor
  } else {
    1.
  };

  let to_px =
    |length| gaps_config.inner_gap.to_px(length, Some(scale_factor));
  (
    to_px(properties.bounds.height()),
    to_px(properties.bounds.width()),
  )
}

#[delegatable_trait]
pub trait TilingSizeGetters: CommonGetters {
  fn tiling_size(&self) -> f32;

  fn set_tiling_size(&self, tiling_size: f32);

  fn gaps_config(&self) -> Ref<'_, GapsConfig>;

  fn set_gaps_config(&self, gaps_config: GapsConfig);

  /// Gets the horizontal and vertical gaps between windows in pixels.
  fn inner_gaps(&self) -> anyhow::Result<(i32, i32)> {
    let monitor = self.monitor().context("No monitor.")?;
    Ok(inner_gaps_px(&self.gaps_config(), &monitor))
  }

  /// Gets the container to resize when resizing a tiling window.
  ///
  /// Returns a `StackContainer` when the window is a direct child of one,
  /// since all stack members share the same rect and resizing the inner
  /// window has no visual effect.
  fn container_to_resize(
    &self,
    is_width_resize: bool,
  ) -> anyhow::Result<Option<TilingContainer>> {
    // When inside a stack, the logical unit to resize is the stack itself.
    let effective_self: TilingContainer =
      match self.parent().and_then(|p| p.as_stack().cloned()) {
        Some(stack) => TilingContainer::Stack(stack),
        None => self.as_tiling_container()?,
      };

    let parent =
      effective_self.direction_container().context("No parent.")?;

    let tiling_direction = parent.tiling_direction();

    // Whether the resize is in the inverse of its tiling direction.
    let is_inverse_resize = match tiling_direction {
      TilingDirection::Horizontal => !is_width_resize,
      TilingDirection::Vertical => is_width_resize,
    };

    // A column can be made wider even without other columns.
    if !is_inverse_resize && column_workspace(&effective_self).is_some() {
      return Ok(Some(effective_self));
    }

    let container_to_resize = if is_inverse_resize {
      match parent {
        // Prevent workspaces from being resized.
        DirectionContainer::Split(parent) => Some(parent.into()),
        DirectionContainer::Workspace(_) => None,
      }
    } else {
      let grandparent = parent.parent().context("No grandparent.")?;

      if effective_self.tiling_siblings().count() > 0 {
        // Container can only be resized if it has siblings.
        Some(effective_self)
      } else {
        // Resize grandparent in layouts like H[1 V[2 H[3]]], where
        // container 3 is resized horizontally.
        match grandparent {
          Container::Split(grandparent) => Some(grandparent.into()),
          _ => None,
        }
      }
    };

    Ok(container_to_resize)
  }
}

/// Implements the `TilingSizeGetters` trait for a given struct.
///
/// Expects that the struct has a wrapping `RefCell` containing a struct
/// with a `tiling_size` field.
#[macro_export]
macro_rules! impl_tiling_size_getters {
  ($struct_name:ident) => {
    impl TilingSizeGetters for $struct_name {
      fn tiling_size(&self) -> f32 {
        self.0.borrow().tiling_size
      }

      fn set_tiling_size(&self, tiling_size: f32) {
        self.0.borrow_mut().tiling_size = tiling_size;
      }

      fn gaps_config(&self) -> Ref<'_, GapsConfig> {
        Ref::map(self.0.borrow(), |inner| &inner.gaps_config)
      }

      fn set_gaps_config(&self, gaps_config: GapsConfig) {
        self.0.borrow_mut().gaps_config = gaps_config;
      }
    }
  };
}
