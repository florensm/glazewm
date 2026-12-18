//! The window overview: a card per workspace of each monitor, its windows
//! drawn from live captures in one composition tree per screen, every
//! motion run by the compositor (see ADR-0004).
//!
//! The WM sends what it shows (`OverviewFrame`, in `model`) and carries
//! out what is picked (`OverviewAction`). Its thread only reacts to
//! messages: input, and frames from the WM. Nothing is stepped per frame.

mod badge;
mod captures;
mod card;
mod drag;
mod face;
mod input;
mod layout;
mod math;
pub(crate) mod model;
mod motion;
mod pacer;
mod pass;
mod picking;
mod screen;
mod search;
mod search_box;
pub(crate) mod settings;
mod settings_keys;
mod settings_paint;
mod settings_panel;
pub(crate) mod style;
mod text;
mod window_visual;

use std::{
  cell::RefCell,
  sync::{mpsc, OnceLock},
  thread,
  time::{Duration, Instant},
};

use windows::{
  core::w,
  Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
    UI::{
      Input::KeyboardAndMouse::VIRTUAL_KEY,
      WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetMessageW, KillTimer, PostMessageW, PostQuitMessage,
        SetForegroundWindow, SetTimer, TranslateMessage, HWND_MESSAGE,
        MSG, SC_KEYMENU, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_KEYDOWN,
        WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER,
      },
    },
  },
};

use self::{
  captures::Feeds,
  drag::{Drag, Press},
  input::{key_intent, Intent},
  motion::Timing,
  pacer::Pacer,
  picking::Selection,
  screen::{Screen, Stage},
};
use crate::{
  overview::model::next_session, platform_impl, text::Fonts, window_class,
  OverviewAction, OverviewFrame, OverviewInput,
};

/// Posted with a `Box<Open>` in `WPARAM`.
const WM_OPEN_OVERVIEW: u32 = WM_APP + 1;

/// Posted with a `Box<OverviewFrame>` in `WPARAM` to change what an open
/// overview shows.
const WM_UPDATE_OVERVIEW: u32 = WM_APP + 2;

/// Posted when the WM's toggle key is pressed while open.
const WM_TOGGLE_OVERVIEW: u32 = WM_APP + 3;

/// Posted to close the overview at once.
const WM_HIDE_OVERVIEW: u32 = WM_APP + 4;

/// Posted with a `Box<OverviewInput>` in `WPARAM`: a keybinding of the
/// WM's pressed while the overview has the keyboard.
const WM_OVERVIEW_INPUT: u32 = WM_APP + 5;

/// Posted with a `Box<OverviewFrame>` in `WPARAM` to close the overview
/// by zooming into what the frame displays.
const WM_HIDE_OVERVIEW_ON: u32 = WM_APP + 6;

/// Posted from the capture thread when a window's capture fails once
/// started.
const WM_CAPTURE_FAILED: u32 = WM_APP + 7;

/// Timer on the control window that ends the zoom into the desktop.
const CLOSE_TIMER: usize = 1;

/// Timer on the control window that closes the overview if the WM never
/// hides it after its last action.
const DONE_TIMER: usize = 2;

/// Posted by the pacer after each DWM frame while DWM thumbnails stand
/// in for captures, to move them with their cards.
const WM_PLACE_THUMBNAILS: u32 = WM_APP + 8;

/// Timer on the control window that stops the captures kept after a
/// close.
const LINGER_TIMER: usize = 4;

/// How long captures run on after a close, so a quick reopen shows them
/// at once.
const LINGER: Duration = Duration::from_secs(3);

/// Timer on the control window that rings the selection once the open
/// zoom ends.
const MARK_TIMER: usize = 5;

/// Timer on the control window that trims what the screens draw once
/// their cards' motions end.
const SETTLE_TIMER: usize = 6;

/// Timer on the control window that closes a pass into the workspace it
/// passes to (see `pass`).
const PASS_TIMER: usize = 7;

/// How long the overview waits for the WM to hide it after its last
/// action.
const DONE_TIMEOUT: Duration = Duration::from_secs(2);

/// What the WM thread posts to open the overview.
struct Open {
  session: u64,
  frame: OverviewFrame,
  /// The workspace a pass goes to, for one playing a switch.
  pass: Option<String>,
}

type ActionCallback = Box<dyn Fn(u64, OverviewAction) + Send + 'static>;

/// The WM's handle to the overview, which lives on a thread of its own.
///
/// The WM thread only ever posts to it, so neither can stall the other.
pub struct NativeOverview {
  /// The overview thread's message-only window, which the WM posts to.
  hwnd: isize,

  /// Frame last posted, to skip posting identical ones. `None` while
  /// hidden.
  last_frame: Option<OverviewFrame>,

  /// New on each open, so actions from an earlier session can be told
  /// apart.
  session: u64,
}

impl NativeOverview {
  /// Starts the overview's thread, with its windows hidden. `on_action` is
  /// called on that thread for each user action, with the session it
  /// happened in.
  pub fn create(on_action: ActionCallback) -> crate::Result<Self> {
    let (ready_tx, ready_rx) = mpsc::channel();

    thread::Builder::new()
      .name("overview".to_string())
      .spawn(move || run(&ready_tx, on_action))
      .map_err(|err| crate::Error::Platform(err.to_string()))?;

    let hwnd = ready_rx
      .recv_timeout(Duration::from_secs(5))
      .map_err(|err| crate::Error::Platform(err.to_string()))??;

    Ok(Self {
      hwnd,
      last_frame: None,
      session: 0,
    })
  }

  /// Opens the overview on `frame`, and takes keyboard focus on the
  /// focused monitor's screen.
  ///
  /// Must be called on the WM thread, not the event loop thread.
  pub fn open(&mut self, frame: OverviewFrame) {
    self.post_open(frame, None);
  }

  /// Plays a switch to workspace `name` through the overview on `frame`:
  /// it opens, the selection moves to `name`'s card, and it picks it, as
  /// if by hand. A key of its own pressed meanwhile leaves it open.
  pub fn pass_to(&mut self, frame: OverviewFrame, name: String) {
    self.post_open(frame, Some(name));
  }

  fn post_open(&mut self, frame: OverviewFrame, pass: Option<String>) {
    self.session = next_session();
    self.last_frame = Some(frame.clone());

    self.post_boxed(
      WM_OPEN_OVERVIEW,
      Open {
        session: self.session,
        frame,
        pass,
      },
    );
  }

  /// Shows `frame` in the open overview.
  pub fn update(&mut self, frame: OverviewFrame) {
    if self.last_frame.is_none()
      || self.last_frame.as_ref() == Some(&frame)
    {
      return;
    }

    self.last_frame = Some(frame.clone());
    self.post_boxed(WM_UPDATE_OVERVIEW, frame);
  }

  /// Takes in the toggle key pressed while open, which cancels it.
  pub fn toggle(&self) {
    self.post(WM_TOGGLE_OVERVIEW, 0);
  }

  /// Hands the open overview `input`. Returns whether it got there: not
  /// if the overview's thread is gone.
  #[must_use]
  pub fn input(&self, input: OverviewInput) -> bool {
    self.post_boxed(WM_OVERVIEW_INPUT, input)
  }

  /// Closes the overview by zooming into the workspace `frame` displays,
  /// as the pick left the WM.
  pub fn hide_on(&mut self, frame: OverviewFrame) {
    if self.last_frame.take().is_some() {
      self.post_boxed(WM_HIDE_OVERVIEW_ON, frame);
    }
  }

  /// Closes the overview at once.
  pub fn hide(&mut self) {
    if self.last_frame.take().is_some() {
      self.post(WM_HIDE_OVERVIEW, 0);
    }
  }

  /// Session of the last open, which the actions of that open carry.
  #[must_use]
  pub fn session(&self) -> u64 {
    self.session
  }

  /// Posts `msg` with `payload` boxed in `WPARAM`, for the window
  /// procedure to free. Returns whether it was posted.
  fn post_boxed<T>(&self, msg: u32, payload: T) -> bool {
    let payload = Box::into_raw(Box::new(payload));
    let is_posted = self.post(msg, payload as usize);

    if !is_posted {
      // SAFETY: The post failed, so the payload is still this side's.
      drop(unsafe { Box::from_raw(payload) });
    }
    is_posted
  }

  /// Returns whether the message was posted: not if the window is gone.
  fn post(&self, msg: u32, wparam: usize) -> bool {
    // SAFETY: Only plain values are passed; a boxed payload goes through
    // `post_boxed`.
    unsafe {
      PostMessageW(HWND(self.hwnd), msg, WPARAM(wparam), LPARAM(0)).is_ok()
    }
  }
}

impl Drop for NativeOverview {
  fn drop(&mut self) {
    self.post(WM_CLOSE, 0);
  }
}

thread_local! {
  /// The overview, owned by its thread's message-only window.
  static OVERVIEW: RefCell<Option<Overview>> = const { RefCell::new(None) };
}

/// Runs the overview's thread: creates its message-only window, then pumps
/// messages until it is destroyed.
fn run(
  ready: &mpsc::Sender<crate::Result<isize>>,
  on_action: ActionCallback,
) {
  // SAFETY: Called once at the start of this thread, which then owns
  // windows and so wants a single-threaded apartment.
  unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
  }

  let control = match create_control_window() {
    Ok(control) => control,
    Err(err) => {
      let _ = ready.send(Err(err));
      return;
    }
  };

  OVERVIEW.with(|cell| {
    *cell.borrow_mut() = Some(Overview::new(control, on_action));
  });
  let _ = ready.send(Ok(control.0));

  let mut msg = MSG::default();
  // SAFETY: `msg` outlives each call and is only read after a message was
  // retrieved into it. `GetMessageW` returns 0 on `WM_QUIT` and -1 on an
  // error, both of which end the loop.
  unsafe {
    while GetMessageW(&raw mut msg, None, 0, 0).0 > 0 {
      TranslateMessage(&raw const msg);
      DispatchMessageW(&raw const msg);
    }
  }
}

/// Runs `f` on the overview, unless it is already borrowed further up the
/// stack.
fn with_overview<T>(f: impl FnOnce(&mut Overview) -> T) -> Option<T> {
  OVERVIEW.with(|cell| {
    let mut overview = cell.try_borrow_mut().ok()?;
    overview.as_mut().map(f)
  })
}

/// The window the WM posts to, which owns the overview.
fn create_control_window() -> crate::Result<HWND> {
  static REGISTERED: OnceLock<()> = OnceLock::new();
  window_class::ensure_class_registered(
    &REGISTERED,
    w!("GlazeWM_OverviewControl"),
    control_proc,
  );

  // SAFETY: The class is registered above.
  let hwnd = unsafe {
    CreateWindowExW(
      WINDOW_EX_STYLE::default(),
      w!("GlazeWM_OverviewControl"),
      w!(""),
      WINDOW_STYLE::default(),
      0,
      0,
      0,
      0,
      HWND_MESSAGE,
      None,
      None,
      None,
    )
  };

  if hwnd.0 == 0 {
    return Err(crate::Error::Platform(
      "Failed to create the overview's control window.".to_string(),
    ));
  }

  Ok(hwnd)
}

/// The overview, owned by its thread: a screen per monitor.
struct Overview {
  /// The thread's control window, which its timers are on.
  control: HWND,

  on_action: ActionCallback,

  /// Session of the last open.
  session: u64,

  /// What is shown. `None` while hidden.
  frame: Option<OverviewFrame>,

  /// Whether it told the WM it is done (e.g. cancelled), and so only
  /// waits for the WM to hide it.
  is_done: bool,

  /// Whether it zooms into the desktop, to hide once there.
  is_closing: bool,

  /// One per monitor, kept hidden between opens.
  screens: Vec<Screen>,

  /// Captures of the windows the screens show.
  feeds: Feeds,

  /// Fonts of `frame`'s font family, by size.
  fonts: Option<(String, Fonts)>,

  /// What is selected, which the keyboard moves and `Enter` goes to.
  selection: Option<Selection>,

  /// Whether the selection is ringed: once the open zoom ends.
  is_marked: bool,

  /// Where the left button went down.
  press: Option<Press>,

  /// The window being dragged.
  drag: Option<Drag>,

  /// Index of the screen with the keyboard, which shows the search.
  keyboard: usize,

  /// What is typed, which greys the windows it misses.
  query: String,

  /// The settings panel's selected row.
  settings_row: usize,

  /// The workspace a pass goes to, while it plays (see `pass`).
  pass: Option<String>,

  /// Moves thumbnails once per frame while any stands in.
  pacer: Pacer,
}

impl Overview {
  fn new(control: HWND, on_action: ActionCallback) -> Self {
    Self {
      control,
      on_action,
      session: 0,
      frame: None,
      is_done: false,
      is_closing: false,
      screens: Vec::new(),
      feeds: Feeds::new(control, WM_CAPTURE_FAILED),
      fonts: None,
      selection: None,
      is_marked: false,
      press: None,
      drag: None,
      keyboard: 0,
      query: String::new(),
      settings_row: 0,
      pass: None,
      pacer: Pacer::default(),
    }
  }

  /// Shows `frame` as session `session` and takes the foreground.
  fn open(
    &mut self,
    session: u64,
    frame: OverviewFrame,
    pass: Option<String>,
  ) {
    let opening = Instant::now();
    self.close();
    self.session = session;
    self.pass = pass;
    self.is_done = false;
    // SAFETY: The timer is on the thread's own control window.
    unsafe {
      let _ = KillTimer(self.control, LINGER_TIMER);
    }
    self.feeds.retry_failed();

    // Shown first as the real desktop, to zoom out of.
    let shown =
      self
        .sync_screens(&frame, false, Stage::Real)
        .and_then(|()| {
          self.screens.iter_mut().try_for_each(|screen| {
            screen.go(None, Stage::Real, Timing::instant()).map(|_| ())
          })
        });
    if let Err(err) = shown {
      tracing::warn!("Failed to open the overview: {err}");
      (self.on_action)(session, OverviewAction::Cancel);
      (self.on_action)(session, OverviewAction::Hidden);
      return;
    }

    // The focused window wears its focused border from the first frame,
    // as on the desktop, and zooms out with it; the selection takes over
    // once the zoom ends.
    for screen in &mut self.screens {
      if let Err(err) = screen.mark(None, frame.focused_window) {
        tracing::debug!("Failed to mark the focused window: {err}");
      }
    }

    // Thumbnails show the windows whose captures have no frame yet.
    let has_thumbnails = self.place_thumbnails(Instant::now());
    for screen in &self.screens {
      screen.raise();
    }

    let focused = frame
      .screens
      .iter()
      .position(|screen| screen.is_focused)
      .unwrap_or(0);
    self.frame = Some(frame);
    self.keyboard = focused;
    self.select_focus();
    self.face_selection(false);
    self.refresh_settings();

    let Some(foreground) = self.screens.get(focused).map(Screen::hwnd)
    else {
      return;
    };

    // Asked for right before it is taken: input reaching another window in
    // between, such as releasing the keys that opened the overview, takes
    // the permission away again.
    platform_impl::send_foreground_input();

    // SAFETY: `foreground` is one of the overview's windows, on this
    // thread.
    if !unsafe { SetForegroundWindow(foreground) }.as_bool() {
      // Left open, it would look like it has the keyboard while keys go on
      // to the window behind it.
      tracing::warn!(
        "The overview could not take the foreground; closing it."
      );
      self.finish(OverviewAction::Cancel);
      self.close();
      return;
    }

    let length = self.zoom(Some(Stage::Real), Stage::Open);
    self.set_timer(MARK_TIMER, length);
    if has_thumbnails {
      self.pacer.start(self.control, WM_PLACE_THUMBNAILS);
    }

    tracing::debug!(
      "The overview opened, session {session}, in {:.1} ms.",
      opening.elapsed().as_secs_f64() * 1000.0
    );
  }

  /// Shows `frame` in the open overview.
  fn update(&mut self, frame: OverviewFrame) {
    if self.frame.is_none() {
      return;
    }

    if self.is_closing {
      return;
    }

    if let Err(err) = self.sync_screens(&frame, true, Stage::Open) {
      tracing::warn!("Failed to update the overview: {err}");
    }
    self.frame = Some(frame);
    self.zoom(None, Stage::Open);

    // A selected workspace that is gone leaves the selection on the
    // WM's focus.
    let is_gone = self.selection.as_ref().is_some_and(|selection| {
      self
        .frame
        .as_ref()
        .and_then(|frame| frame.screens.get(selection.screen))
        .is_none_or(|screen| {
          screen
            .workspaces
            .iter()
            .all(|workspace| workspace.name != selection.workspace)
        })
    });
    if is_gone {
      self.select_focus();
      self.face_selection(true);
    }
    // New windows and titles are searched too.
    if !self.query.is_empty() {
      self.refresh_search(false);
    }
    self.refresh_settings();
    if self.is_marked {
      self.mark();
    }
  }

  /// Closes by zooming into the workspace `frame` displays on each
  /// screen, then hides.
  fn hide_on(&mut self, frame: OverviewFrame) {
    if self.frame.is_none() || self.is_closing {
      return;
    }

    // Nothing is picked from here on.
    self.is_done = true;
    self.is_closing = true;
    // SAFETY: The timer is on the thread's own control window.
    unsafe {
      let _ = KillTimer(self.control, DONE_TIMER);
    }

    if let Err(err) = self.sync_screens(&frame, true, Stage::Open) {
      tracing::warn!("Failed to update the overview to close: {err}");
    }
    self.frame = Some(frame);
    self.is_marked = false;
    self.unmark();
    let length = self.zoom(None, Stage::Real);
    if !self.set_timer(CLOSE_TIMER, length) {
      self.close();
    }
  }

  /// Sets timer `timer` to fire after `length`. Returns whether it did:
  /// not for no time.
  fn set_timer(&self, timer: usize, length: Duration) -> bool {
    // SAFETY: The timer is on the thread's own control window.
    !length.is_zero()
      && unsafe { SetTimer(self.control, timer, millis(length), None) }
        != 0
  }

  /// Moves every screen from `from`, or from where it is, to `to`, as the
  /// shown frame's style times it. Returns how long the slowest takes,
  /// its cards' staggered starts included.
  fn zoom(&mut self, from: Option<Stage>, to: Stage) -> Duration {
    let Some(frame) = &self.frame else {
      return Duration::ZERO;
    };
    let (duration_ms, easing) =
      frame.style.cards.transition_timing(to == Stage::Real);
    let timing = Timing::new(duration_ms, easing);
    let mut length = timing.duration;
    for screen in &mut self.screens {
      match screen.go(from, to, timing) {
        Ok(taken) => length = length.max(taken),
        Err(err) => {
          tracing::warn!("Failed to move an overview screen: {err}");
        }
      }
    }
    self.settle_after(length);
    length
  }

  /// Trims what the screens draw once a move within the overview just
  /// started ends, or at once for one taking no time.
  fn settle_after_motion(&mut self) {
    let length = self.frame.as_ref().map_or(Duration::ZERO, |frame| {
      let (duration_ms, easing) = frame.style.cards.move_timing();
      Timing::new(duration_ms, easing).duration
    });
    self.settle_after(length);
  }

  /// Trims what the screens draw after `length`, or at once for none.
  fn settle_after(&mut self, length: Duration) {
    if !self.set_timer(SETTLE_TIMER, length) {
      self.settle();
    }
  }

  fn settle(&mut self) {
    for screen in &mut self.screens {
      if let Err(err) = screen.settle() {
        tracing::debug!("Failed to settle an overview screen: {err}");
      }
    }
  }

  /// Moves the DWM thumbnails standing in for captures with their cards.
  /// Returns whether any is left.
  fn place_thumbnails(&mut self, at: Instant) -> bool {
    let mut is_left = false;
    for screen in &mut self.screens {
      is_left |= screen.place_thumbnails(at);
    }
    is_left
  }

  /// Keeps a screen per monitor of `frame`, each showing that monitor's
  /// workspaces.
  fn sync_screens(
    &mut self,
    frame: &OverviewFrame,
    is_shown: bool,
    stage: Stage,
  ) -> crate::Result<()> {
    let count = frame.screens.len();
    self.screens.truncate(count);
    while self.screens.len() < count {
      self.screens.push(Screen::new()?);
    }

    let family = &frame.style.font_family;
    let fonts = match &mut self.fonts {
      Some((shown, fonts)) if shown == family => fonts,
      fonts => &mut fonts.insert((family.clone(), Fonts::new(family))).1,
    };
    for (screen, monitor) in self.screens.iter_mut().zip(&frame.screens) {
      screen.show(
        monitor,
        &frame.style,
        &mut self.feeds,
        fonts,
        is_shown,
        stage,
      )?;
    }
    self.feeds.drop_unused();
    Ok(())
  }

  /// Hides the overview, keeping its screens for the next open, and tells
  /// the WM it did.
  fn close(&mut self) {
    self.pacer.stop();
    // SAFETY: The timers are on the thread's own control window.
    unsafe {
      let _ = KillTimer(self.control, CLOSE_TIMER);
      let _ = KillTimer(self.control, DONE_TIMER);
      let _ = KillTimer(self.control, MARK_TIMER);
      let _ = KillTimer(self.control, SETTLE_TIMER);
    }
    self.end_pass();
    self.is_closing = false;
    self.is_marked = false;
    self.selection = None;
    self.press = None;
    self.end_drag();
    self.query.clear();
    self.settings_row = 0;
    if self.frame.take().is_none() {
      return;
    }

    for screen in &mut self.screens {
      screen.hide();
    }
    // SAFETY: The timer is on the thread's own control window.
    if unsafe {
      SetTimer(self.control, LINGER_TIMER, millis(LINGER), None)
    } == 0
    {
      self.feeds.clear();
    }
    (self.on_action)(self.session, OverviewAction::Hidden);
  }

  /// Sends `action`, keeping the overview open.
  fn send(&self, action: OverviewAction) {
    (self.on_action)(self.session, action);
  }

  /// Sends `action`, the last of the open, unless one already was; the WM
  /// then hides the overview once focus moved on.
  fn finish(&mut self, action: OverviewAction) {
    if std::mem::replace(&mut self.is_done, true) {
      return;
    }
    (self.on_action)(self.session, action);

    // SAFETY: The timer is on the thread's own control window.
    unsafe {
      SetTimer(self.control, DONE_TIMER, millis(DONE_TIMEOUT), None);
    }
  }

  /// Closes on losing the foreground to another window, unless it is
  /// done and waits for the WM to hide it.
  fn on_activate(&mut self, wparam: WPARAM, lparam: LPARAM) {
    // The low word of `wparam` is the activation state, and `lparam` the
    // window being activated.
    let is_inactive = (wparam.0 & 0xffff) == WA_INACTIVE as usize;
    let is_to_own =
      self.screens.iter().any(|screen| screen.is(HWND(lparam.0)));

    if is_inactive && !is_to_own && self.frame.is_some() && !self.is_done {
      tracing::debug!("The overview lost the foreground; closing.");
      // Told first, so closing also stops the wait for the WM to hide it.
      self.finish(OverviewAction::Deactivated);
      self.close();
    }
  }

  /// Handles timer `timer` of the control window firing.
  fn on_timer(&mut self, timer: usize, is_open: bool) {
    match timer {
      CLOSE_TIMER => self.close(),
      MARK_TIMER => {
        // SAFETY: The timer is on the thread's own control window.
        unsafe {
          let _ = KillTimer(self.control, MARK_TIMER);
        }
        if is_open {
          self.is_marked = true;
          self.mark();
          self.step_pass();
        }
      }
      PASS_TIMER => {
        if is_open {
          self.finish_pass();
        } else {
          self.end_pass();
        }
      }
      SETTLE_TIMER => {
        // SAFETY: The timer is on the thread's own control window.
        unsafe {
          let _ = KillTimer(self.control, SETTLE_TIMER);
        }
        if self.frame.is_some() {
          self.settle();
        }
      }
      LINGER_TIMER => {
        // SAFETY: The timer is on the thread's own control window.
        unsafe {
          let _ = KillTimer(self.control, LINGER_TIMER);
        }
        if self.frame.is_none() {
          self.feeds.clear();
        }
      }
      DONE_TIMER => {
        tracing::warn!("The WM never hid the overview; closing it.");
        self.close();
      }
      _ => {}
    }
  }

  /// Handles a message to the control window or a screen's window.
  /// Returns `None` for the default handling.
  fn handle(
    &mut self,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> Option<LRESULT> {
    let is_open = self.frame.is_some() && !self.is_done;
    // A pass plays without the cursor, which would select what it rests
    // on.
    if is_open
      && self.pass.is_none()
      && self.on_mouse(hwnd, msg, wparam, lparam)
    {
      return Some(LRESULT(0));
    }

    match msg {
      WM_OPEN_OVERVIEW => {
        // SAFETY: Posted by `NativeOverview::open` with an owned
        // payload.
        let open = unsafe { Box::from_raw(wparam.0 as *mut Open) };
        self.open(open.session, open.frame, open.pass);
      }
      WM_UPDATE_OVERVIEW => {
        // SAFETY: Posted by `NativeOverview::update` with an owned
        // frame.
        let frame =
          unsafe { Box::from_raw(wparam.0 as *mut OverviewFrame) };
        self.update(*frame);
      }
      WM_TOGGLE_OVERVIEW if is_open => self.on_intent(Intent::Cancel),
      // Shown again without the windows that can't be captured.
      WM_CAPTURE_FAILED if is_open && self.feeds.has_failed() => {
        if let Some(frame) = self.frame.clone() {
          self.update(frame);
        }
      }
      WM_OVERVIEW_INPUT => {
        // SAFETY: Posted by `NativeOverview::input` with an owned
        // input.
        let input =
          unsafe { Box::from_raw(wparam.0 as *mut OverviewInput) };
        if is_open && !self.on_pass_input(&input) {
          self.on_input(*input);
        }
      }
      WM_HIDE_OVERVIEW => self.close(),
      WM_HIDE_OVERVIEW_ON => {
        // SAFETY: Posted by `NativeOverview::hide_on` with an owned
        // frame.
        let frame =
          unsafe { Box::from_raw(wparam.0 as *mut OverviewFrame) };
        self.hide_on(*frame);
      }
      WM_TIMER => self.on_timer(wparam.0, is_open),
      badge::WM_WINDOW_ICON => {
        let hwnd = wparam.0.cast_signed();
        if let Some((_, fonts)) = &mut self.fonts {
          for screen in &mut self.screens {
            screen.redraw_badge(hwnd, fonts);
          }
        }
      }
      WM_PLACE_THUMBNAILS => {
        self.pacer.took();
        // Placed for the frame to come, which the compositor draws its own
        // motions at.
        if !self.place_thumbnails(Instant::now() + Pacer::period(wparam)) {
          self.pacer.stop();
        }
      }
      WM_ACTIVATE => {
        self.on_activate(wparam, lparam);
        // Gives the window keyboard focus on activation.
        return None;
      }
      // Releasing the `Alt` of the binding that opened the overview would
      // otherwise enter menu mode, swallowing the next key press.
      WM_SYSCOMMAND if (wparam.0 & 0xfff0) == SC_KEYMENU as usize => {}
      // `WM_SYSKEYDOWN` while the `Alt` that opened it is still held.
      WM_CHAR if is_open && !self.is_settings_open() => {
        self.end_pass();
        if let Some(typed) =
          u32::try_from(wparam.0).ok().and_then(char::from_u32)
        {
          self.on_char(typed);
        }
      }
      WM_KEYDOWN | WM_SYSKEYDOWN if is_open => {
        #[allow(clippy::cast_possible_truncation)]
        let key = VIRTUAL_KEY(wparam.0 as u16);
        // Bit 29 of a system key's `lparam`: `Alt` is held.
        let alt = msg == WM_SYSKEYDOWN && (lparam.0 >> 29) & 1 == 1;
        // Only keys that do something end a pass: not the `Alt` of the
        // binding that started it, repeating as it is held.
        let intent = key_intent(key, alt);
        if intent.is_some() {
          self.end_pass();
        }
        if alt || !self.on_settings_key(key) {
          self.on_intent(intent?);
        }
      }
      _ => return None,
    }

    Some(LRESULT(0))
  }
}

/// `duration` in whole milliseconds, for a timer.
fn millis(duration: Duration) -> u32 {
  u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

/// Window procedure of the control window.
unsafe extern "system" fn control_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  match msg {
    WM_CLOSE => {
      let _ = DestroyWindow(hwnd);
      return LRESULT(0);
    }
    WM_DESTROY => {
      // Dropped while no longer borrowed: the screens' windows and trees
      // go with it.
      OVERVIEW.with(|cell| {
        if let Ok(mut overview) = cell.try_borrow_mut() {
          overview.take();
        }
      });
      PostQuitMessage(0);
      return LRESULT(0);
    }
    _ => {}
  }

  with_overview(|overview| overview.handle(hwnd, msg, wparam, lparam))
    .flatten()
    .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Window procedure of a screen's window.
unsafe extern "system" fn screen_proc(
  hwnd: HWND,
  msg: u32,
  wparam: WPARAM,
  lparam: LPARAM,
) -> LRESULT {
  if window_class::is_close_request(msg, wparam) {
    return LRESULT(0);
  }

  // Showing, hiding and activating the window send it messages while the
  // overview is borrowed; those get the default handling.
  with_overview(|overview| overview.handle(hwnd, msg, wparam, lparam))
    .flatten()
    .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
}
