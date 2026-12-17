//! What keys do in the overview.

use windows::Win32::UI::Input::KeyboardAndMouse::{
  VIRTUAL_KEY, VK_ESCAPE,
};

/// What the user asked of the overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
  /// Close without a pick, giving focus back to the window that had it.
  Cancel,
}

/// What pressing `key` asks for, if anything.
pub(super) fn key_intent(key: VIRTUAL_KEY) -> Option<Intent> {
  (key == VK_ESCAPE).then_some(Intent::Cancel)
}

#[cfg(test)]
mod tests {
  use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_ESCAPE, VK_MENU, VK_RETURN, VK_W,
  };

  use super::{key_intent, Intent};

  #[test]
  fn escape_cancels_and_other_keys_do_nothing_yet() {
    assert_eq!(key_intent(VK_ESCAPE), Some(Intent::Cancel));
    for key in [VK_RETURN, VK_MENU, VK_W] {
      assert_eq!(key_intent(key), None, "{key:?}");
    }
  }
}
