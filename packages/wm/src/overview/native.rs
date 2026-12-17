//! The overview's runtime, as `overview.engine` picks it.

use wm_common::OverviewEngine;
use wm_platform::{
  NativeOverview, NativeOverviewV2, OverviewAction, OverviewFrame,
  OverviewInput, OverviewLayoutMode,
};

type ActionCallback = Box<dyn Fn(u64, OverviewAction) + Send + 'static>;

/// One of the overview's runtimes, which share their contract with the
/// WM: frames in, actions out.
pub(super) enum Native {
  Classic(NativeOverview),
  V2(NativeOverviewV2),
}

impl Native {
  /// Starts the runtime of `engine`.
  pub(super) fn create(
    engine: OverviewEngine,
    on_action: ActionCallback,
  ) -> anyhow::Result<Self> {
    Ok(match engine {
      OverviewEngine::Classic => {
        Self::Classic(NativeOverview::create(on_action)?)
      }
      OverviewEngine::V2 => Self::V2(NativeOverviewV2::create(on_action)?),
    })
  }

  pub(super) fn engine(&self) -> OverviewEngine {
    match self {
      Self::Classic(_) => OverviewEngine::Classic,
      Self::V2(_) => OverviewEngine::V2,
    }
  }

  /// Opens on `frame`; v2 has a single layout, so ignores `layout`.
  pub(super) fn open(
    &mut self,
    frame: OverviewFrame,
    layout: OverviewLayoutMode,
  ) {
    match self {
      Self::Classic(native) => native.open(frame, layout),
      Self::V2(native) => native.open(frame),
    }
  }

  pub(super) fn update(&mut self, frame: OverviewFrame) {
    match self {
      Self::Classic(native) => native.update(frame),
      Self::V2(native) => native.update(frame),
    }
  }

  /// Takes in `toggle-overview` while open: the classic overview goes to
  /// `layout`, or closes if it shows that; v2 closes.
  pub(super) fn toggle(&self, layout: OverviewLayoutMode) {
    match self {
      Self::Classic(native) => native.toggle(layout),
      Self::V2(native) => native.toggle(),
    }
  }

  pub(super) fn input(&self, input: OverviewInput) -> bool {
    match self {
      Self::Classic(native) => native.input(input),
      Self::V2(native) => native.input(input),
    }
  }

  /// Closes on the frame the pick brought on screen; v2 has no zoom into
  /// the pick yet, so closes at once.
  pub(super) fn hide_on(&mut self, frame: OverviewFrame) {
    match self {
      Self::Classic(native) => native.hide_on(frame),
      Self::V2(native) => native.hide(),
    }
  }

  pub(super) fn hide(&mut self) {
    match self {
      Self::Classic(native) => native.hide(),
      Self::V2(native) => native.hide(),
    }
  }

  pub(super) fn session(&self) -> u64 {
    match self {
      Self::Classic(native) => native.session(),
      Self::V2(native) => native.session(),
    }
  }
}
