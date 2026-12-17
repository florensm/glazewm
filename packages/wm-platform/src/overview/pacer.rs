//! Wakes the overview's thread once per composed frame, so what it moves
//! itself, DWM thumbnails, keeps step with what the compositor animates.

use std::{
  sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
  },
  time::{Duration, Instant},
};

use windows::Win32::{
  Foundation::{HWND, LPARAM, WPARAM},
  UI::WindowsAndMessaging::PostMessageW,
};

/// Bounds of the frame time posted, in microseconds: 250 Hz to 30 Hz.
const PERIOD_US: (u64, u64) = (4_000, 34_000);

#[derive(Default)]
struct Shared {
  is_running: AtomicBool,
  /// Whether a posted message isn't taken yet, so a busy thread isn't
  /// flooded.
  is_pending: AtomicBool,
}

/// A thread posting a message per DWM frame while started.
#[derive(Default)]
pub(super) struct Pacer {
  shared: Option<Arc<Shared>>,
}

impl Pacer {
  /// Posts `msg` to `control` after each DWM frame until stopped, its
  /// `WPARAM` the time between the last two frames in microseconds.
  pub fn start(&mut self, control: HWND, msg: u32) {
    if self.shared.is_some() {
      return;
    }
    let shared = Arc::new(Shared::default());
    shared.is_running.store(true, Ordering::Release);
    let control = control.0;
    let thread = Arc::clone(&shared);
    let spawned = std::thread::Builder::new()
      .name("overview-pacer".to_string())
      .spawn(move || run(&thread, HWND(control), msg));
    match spawned {
      Ok(_) => self.shared = Some(shared),
      Err(err) => {
        tracing::warn!("Failed to start the overview pacer: {err}");
      }
    }
  }

  /// Lets the next frame post again; call on taking its message.
  pub fn took(&self) {
    if let Some(shared) = &self.shared {
      shared.is_pending.store(false, Ordering::Release);
    }
  }

  /// Stops posting; the thread ends after its frame.
  pub fn stop(&mut self) {
    if let Some(shared) = self.shared.take() {
      shared.is_running.store(false, Ordering::Release);
    }
  }

  /// The frame time a message's `wparam` carries.
  pub fn period(wparam: WPARAM) -> Duration {
    Duration::from_micros(wparam.0 as u64)
  }
}

impl Drop for Pacer {
  fn drop(&mut self) {
    self.stop();
  }
}

fn run(shared: &Shared, control: HWND, msg: u32) {
  let mut last = Instant::now();
  while shared.is_running.load(Ordering::Acquire) {
    crate::dwm_flush();
    let now = Instant::now();
    let gone = now.duration_since(last);
    last = now;
    // `DwmFlush` returns at once while nothing composes; don't spin.
    if gone < Duration::from_millis(1) {
      std::thread::sleep(Duration::from_millis(4));
      continue;
    }

    if shared.is_pending.swap(true, Ordering::AcqRel) {
      continue;
    }
    #[allow(clippy::cast_possible_truncation)]
    let period =
      (gone.as_micros() as u64).clamp(PERIOD_US.0, PERIOD_US.1) as usize;
    // SAFETY: `control` is the overview's control window; posting to a
    // window gone since only fails.
    if unsafe { PostMessageW(control, msg, WPARAM(period), LPARAM(0)) }
      .is_err()
    {
      break;
    }
  }
}
