//! The window overview's runtime: a thread of its own running a
//! full-screen window per monitor, with every card, window, highlight and
//! hint on them composited by DWM.
//!
//! Each picture is drawn once into a composition surface, and shown on the
//! overview as a thumbnail of it; window previews are thumbnails of live
//! captures (see `thumbnail`). An animation frame therefore draws
//! nothing: it only moves, scales and turns thumbnails. Selection and
//! hover are highlights moved over the cards rather than drawn into them,
//! so going through the workspaces redraws nothing either.
//!
//! One `Interaction` spans every monitor's screen, so the keyboard,
//! searches and dragged windows go from one screen to the next; each
//! `Screen` draws its own part of it.

mod cards;
mod effects;
mod ghost;
mod overlays;
mod pacing;
mod scene_badges;
mod scene_borders;
mod scenes;
mod screen;
mod stats;

use std::{
  cell::RefCell,
  collections::{HashMap, VecDeque},
  sync::{mpsc, OnceLock},
  thread,
  time::{Duration, Instant},
};

use windows::{
  core::w,
  Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{
      Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
      SystemServices::MK_SHIFT,
    },
    UI::{
      Controls::WM_MOUSELEAVE,
      Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture,
        TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_0,
        VK_9, VK_A, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
        VK_ESCAPE, VK_F1, VK_F2, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU,
        VK_LSHIFT, VK_LWIN, VK_MENU, VK_OEM_MINUS, VK_RCONTROL, VK_RETURN,
        VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
        VK_TAB, VK_UP, VK_Z,
      },
      WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetCursorPos, LoadCursorW, PeekMessageW, PostMessageW,
        PostQuitMessage, SetCursor, SetForegroundWindow, TranslateMessage,
        WaitMessage, HTCLIENT, HWND_MESSAGE, IDC_ARROW, IDC_HAND,
        IDC_SIZEALL, MSG, PM_REMOVE, SC_KEYMENU, WA_INACTIVE, WHEEL_DELTA,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CHAR,
        WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_QUIT, WM_SETCURSOR, WM_SYSCOMMAND,
        WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_NOACTIVATE,
        WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
      },
    },
  },
};

use self::{
  effects::Effects,
  ghost::Ghost,
  overlays::Overlays,
  pacing::{FrameTime, Registration, StepTimes, LOGGED_OPEN_TICKS},
  scene_badges::SceneBadges,
  scene_borders::SceneBorders,
  stats::MotionStats,
};
use crate::{
  overview::{
    chrome::{picture_rect, CardPicture, SearchControls},
    effects::Entrance,
    glide::Glide,
    layout::{
      Camera, CardMetrics, CardView, Placement, RectF, Spring, Zoom,
    },
    model::next_session,
    scene::Scene,
    settings::{SettingsFocus, SettingsLayout},
    state::{
      all_workspaces, Hit, Interaction, Key, Modifier, ScreenFocus,
      SearchField, ShortcutGroup, WmFocus,
    },
    tab_bars::CardTabBar,
    thumbnail::{self, Thumbnail, Tilt},
    thumbnails::{Picture, Preview},
  },
  platform_impl::{self, composition::OverviewBackdrop, overview_visuals},
  window_class::{self, mouse_position},
  window_icons, DxgiVsyncWaiter, FrameClock, OverviewAction,
  OverviewFrame, OverviewInput, OverviewLayoutMode, OverviewPick,
  OverviewScreen, OverviewSettingsAction, OverviewStyle,
  OverviewWorkspace, OverviewZoomStyle, Rect,
};

/// Posted with a `Box<Open>` in `WPARAM`.
const WM_OPEN_OVERVIEW: u32 = WM_APP + 1;

/// Posted with a `Box<OverviewFrame>` in `WPARAM` to change what an open
/// overview shows.
const WM_UPDATE_OVERVIEW: u32 = WM_APP + 2;

/// Posted with the requested layout's index in the style's layouts in
/// `WPARAM`.
const WM_TOGGLE_OVERVIEW: u32 = WM_APP + 3;

/// Posted to close the overview.
const WM_HIDE_OVERVIEW: u32 = WM_APP + 4;

/// Posted by the icon thread once an icon is cached.
const WM_ICON_READY: u32 = WM_APP + 5;

/// Posted with a `Box<OverviewInput>` in `WPARAM`: a keybinding of the
/// WM's pressed while the overview has the keyboard.
const WM_OVERVIEW_INPUT: u32 = WM_APP + 6;

/// Longest an open waits for the captures of the windows it zooms out of
/// to show their first frame. Those that take longer fade in as they come.
const FIRST_FRAMES_WAIT: Duration = Duration::from_millis(200);

/// How long the zoom into a pick waits for the WM to carry it out before
/// starting regardless, a safety net for a pick it never answers.
///
/// Generous on purpose: switching workspaces moves every window of both,
/// and some apps answer a move slowly. A zoom that sets off sooner heads
/// for where the windows were, then veers off once the WM's answer says
/// where they landed.
const PICK_TIMEOUT: Duration = Duration::from_millis(400);

/// How many monitor widths a notch of the wheel pans the stack's strip.
const PAN_PER_NOTCH: f32 = 0.5;

/// What the WM thread posts to open the overview.
struct Open {
  session: u64,
  frame: OverviewFrame,
  layout: OverviewLayoutMode,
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

  /// Opens the overview on `frame`, laid out as `layout`, and takes
  /// keyboard focus on the focused monitor's screen.
  ///
  /// Must be called on the WM thread, not the event loop thread.
  pub fn open(
    &mut self,
    frame: OverviewFrame,
    layout: OverviewLayoutMode,
  ) {
    self.session = next_session();
    self.last_frame = Some(frame.clone());

    self.post_boxed(
      WM_OPEN_OVERVIEW,
      Open {
        session: self.session,
        frame,
        layout,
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

  /// Switches the open overview to `layout`, or cancels it if it already
  /// shows that.
  pub fn toggle(&self, layout: OverviewLayoutMode) {
    self.post(WM_TOGGLE_OVERVIEW, layout.index);
  }

  /// Hands the open overview `input`, which it acts on as on a key of
  /// its own, or drops once it is closing. Returns whether it got there:
  /// not if the overview's thread is gone.
  #[must_use]
  pub fn input(&self, input: OverviewInput) -> bool {
    self.post_boxed(WM_OVERVIEW_INPUT, input)
  }

  /// Closes the overview once its zoom into the picked workspace ends.
  ///
  /// `frame` is shown first if it scrolled a workspace's strip (e.g. to
  /// bring the picked window into view), so the zoom lands on the columns
  /// now on screen. Otherwise only its windows' looks are, so the zoom
  /// shows the borders where the pick moved them, laid out as before.
  pub fn hide_on(&mut self, frame: OverviewFrame) {
    let shown = self.last_frame.as_ref().map(|last| {
      if is_strip_scrolled(&last.screens, &frame.screens) {
        frame
      } else {
        let mut restyled = last.clone();
        restyled.focused_window = frame.focused_window;
        restyle_windows(&mut restyled.screens, &frame.screens);
        restyled
      }
    });

    if let Some(shown) = shown {
      self.update(shown);
    }
    self.hide();
  }

  /// Closes the overview.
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

/// Gives the windows of `screens` the looks they have in `new`: their
/// opacity, overlays and border, which a change of focus moves.
fn restyle_windows(
  screens: &mut [OverviewScreen],
  new: &[OverviewScreen],
) {
  let looks = new
    .iter()
    .flat_map(|screen| &screen.workspaces)
    .flat_map(|workspace| &workspace.windows)
    .map(|window| (window.hwnd, window))
    .collect::<HashMap<_, _>>();

  for window in screens
    .iter_mut()
    .flat_map(|screen| &mut screen.workspaces)
    .flat_map(|workspace| &mut workspace.windows)
  {
    if let Some(look) = looks.get(&window.hwnd) {
      window.opacity = look.opacity;
      window.overlays.clone_from(&look.overlays);
      window.border = look.border;
    }
  }
}

/// Whether a workspace on a screen in both `old` and `new` shows other
/// content.
fn is_strip_scrolled(
  old: &[OverviewScreen],
  new: &[OverviewScreen],
) -> bool {
  new.iter().any(|screen| {
    let Some(old) = old.iter().find(|old| old.id == screen.id) else {
      return false;
    };

    screen.workspaces.iter().any(|workspace| {
      old.workspaces.iter().any(|other| {
        other.name == workspace.name
          && other.content_rect != workspace.content_rect
      })
    })
  })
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
/// messages, stepping animations once per display refresh while any are
/// running.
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

  // Scheduled as the WM's animation thread is, so a busy machine doesn't
  // hold up its frames. While closed it waits for messages, costing
  // nothing.
  let _mmcss = crate::try_set_thread_mmcss();

  let mut msg = MSG::default();
  loop {
    // SAFETY: `msg` outlives each call and is only read after a message
    // was retrieved into it.
    unsafe {
      while PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE).as_bool() {
        if msg.message == WM_QUIT {
          return;
        }
        let dispatched = Instant::now();
        TranslateMessage(&raw const msg);
        DispatchMessageW(&raw const msg);
        log_stall(dispatched, || format!("message {:#x}", msg.message));
      }
    }

    let ticked = Instant::now();
    let vsync = with_overview(|overview| {
      overview.is_animating = overview.tick();
      overview.is_animating.then(|| overview.vsync.clone())
    })
    .flatten();
    log_stall(ticked, || "a frame's work".to_string());

    match vsync {
      Some(waiter) => {
        let wait_started = Instant::now();
        wait_for_frame(waiter.as_ref());
        log_stall(wait_started, || "the wait for the display".to_string());
        with_overview(|overview| overview.note_vblank(Instant::now()));
      }
      // SAFETY: No preconditions.
      None => unsafe {
        let _ = WaitMessage();
      },
    }
  }
}

/// Longest the overview thread spends on one step of its loop before it
/// is logged: about three frames at 60 Hz, which shows as a stutter.
const STALL_LOG_AFTER: Duration = Duration::from_millis(50);

/// Logs, at debug level, a step of the overview thread's loop that began
/// at `started` and held the thread past [`STALL_LOG_AFTER`].
fn log_stall(started: Instant, step: impl FnOnce() -> String) {
  let took = started.elapsed();
  if took >= STALL_LOG_AFTER {
    tracing::debug!(
      "Overview thread held {:.1} ms by {}.",
      took.as_secs_f64() * 1000.0,
      step()
    );
  }
}

/// Waits for the next display refresh, so each animation step lands in a
/// frame of its own.
fn wait_for_frame(waiter: Option<&DxgiVsyncWaiter>) {
  let started = Instant::now();

  if !waiter.is_some_and(DxgiVsyncWaiter::wait) {
    crate::dwm_flush();
  }

  // Neither wait is guaranteed to block (e.g. with nothing composited),
  // and a busy loop would starve DWM itself.
  if started.elapsed() < Duration::from_millis(2) {
    thread::sleep(Duration::from_millis(4));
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

/// A screen's full-screen window, hidden.
fn create_screen_window() -> crate::Result<HWND> {
  static REGISTERED: OnceLock<()> = OnceLock::new();
  window_class::ensure_class_registered(
    &REGISTERED,
    w!("GlazeWM_Overview"),
    screen_proc,
  );

  // `WS_EX_NOREDIRECTIONBITMAP`: the backdrop is a composition visual tree
  // rooted on the window, with the thumbnails drawn above it.
  // `WS_EX_NOACTIVATE`: clicking a screen leaves the foreground, and so
  // the keyboard, on the one the overview opened with; each still takes
  // the foreground when asked to.
  //
  window_class::create_popup(
    w!("GlazeWM_Overview"),
    WS_EX_TOPMOST
      | WS_EX_TOOLWINDOW
      | WS_EX_NOREDIRECTIONBITMAP
      | WS_EX_NOACTIVATE,
    &Rect::from_xy(0, 0, 0, 0),
    "overview",
  )
}

/// A card's picture kept from one open to the next.
struct KeptCard {
  name: String,
  picture: Picture,
  drawn: CardPicture,
}

/// Most cards' pictures kept between opens: up to a strip wide each, and
/// twice over with the GPU's copy.
const MAX_KEPT_CARDS: usize = 12;

/// A workspace's card.
struct Card {
  cx: Spring,
  cy: Spring,
  scale: Spring,
  /// How far it leans toward the cursor, from -1 to 1 across and down.
  lean_x: Spring,
  lean_y: Spring,
  alpha: Glide,

  /// How far it has faded in since its thumbnails were registered, which
  /// an open does for cards but the shown one over its first frames.
  arrival: Spring,

  /// Its size, wider than normal for a wide workspace.
  metrics: CardMetrics,

  /// How its workspace maps onto it.
  view: CardView,

  previews: Vec<Preview>,

  /// Its stacks' tab bars, each under its stack's window.
  tab_bars: Vec<CardTabBar>,

  picture: Picture,

  /// What `picture` shows, to skip redrawing it unchanged.
  drawn: Option<CardPicture>,

  /// Bumped as icons of its windows arrive, so it and its tab bars
  /// redraw, and no other card.
  icons: u64,
}

impl Card {
  /// Moves within about `settle_ms` from now on, with `bounce`; it fades
  /// at the pace it is aimed with.
  fn retune(&mut self, settle_ms: f32, bounce: f32) {
    for spring in [
      &mut self.cx,
      &mut self.cy,
      &mut self.scale,
      &mut self.lean_x,
      &mut self.lean_y,
    ] {
      spring.retune(settle_ms);
      spring.set_bounce(bounce);
    }
  }

  /// Turns everything on it as `tilt` says, or lays it flat for `None`.
  fn set_tilt(&mut self, tilt: Option<Tilt>) {
    self.picture.set_tilt(tilt);
    for bar in &mut self.tab_bars {
      bar.picture.set_tilt(tilt);
    }
    for preview in &mut self.previews {
      preview.set_tilt(tilt);
    }
  }

  /// Its pictures, unregistered, for reuse.
  fn into_pictures(self) -> impl Iterator<Item = Picture> {
    std::iter::once(self.picture)
      .chain(self.tab_bars.into_iter().map(|bar| bar.picture))
      .map(|mut picture| {
        picture.unregister();
        picture
      })
  }

  fn placement(&self) -> Placement {
    Placement {
      cx: self.cx.value,
      cy: self.cy.value,
      scale: self.scale.value,
      opacity: self.alpha.value(),
    }
  }
}

/// What placing a card depends on besides the card itself.
struct PlaceContext {
  camera: Camera,
  /// How far the overview is open.
  fade: f32,
  /// How strongly names and highlights show at that openness.
  chrome: f32,
  /// How strongly windows' border and backdrop overlays show.
  overlays: f32,
  /// Window whose overlays show in full regardless, zooms included: the
  /// focused one, which a pick makes the picked one, so its border and
  /// backdrop ride with it.
  active: Option<isize>,
  /// Workspace whose windows' overlays show in full regardless, zooms
  /// included: the one zoomed out of or into.
  riding: Option<usize>,
  /// How strongly the overview shows over the desktop as a whole: the
  /// openness while it fades in or out, else fully.
  presence: f32,
  /// The screen's own rect.
  view: RectF,
  /// Card the screen zooms out of or into.
  zoom_card: Option<usize>,
  /// Card whose windows show in the scene lifted off it, not on it.
  lifted: Option<usize>,
  /// Cards popping in on open, and how long ago it opened, while they do.
  entrance: Option<(Entrance, f32)>,
  /// How far a card leaning all the way turns toward the cursor.
  lean_degrees: f32,
}

impl PlaceContext {
  /// How strongly the border and backdrop overlays of window `hwnd`, on
  /// workspace `index`, show.
  fn overlays_of(&self, index: usize, hwnd: isize) -> f32 {
    if self.active == Some(hwnd) || self.riding == Some(index) {
      1.0
    } else {
      self.overlays
    }
  }
}

/// How card `card`, shown at `rect`, turns as it leans toward the cursor
/// as far as `degrees` at most, if it does.
fn card_tilt(
  card: &Card,
  rect: &RectF,
  degrees: f32,
  view: &RectF,
) -> Option<Tilt> {
  let toward = (card.lean_x.value, card.lean_y.value);
  (degrees > 0.0 && (toward.0.abs() > 1e-3 || toward.1.abs() > 1e-3)).then(
    || {
      thumbnail::lean_tilt(
        rect.center(),
        toward,
        degrees,
        view.w * LEAN_VIEW_DISTANCE,
      )
    },
  )
}

/// How far in front of a leaning card it is seen from, in screen widths.
const LEAN_VIEW_DISTANCE: f32 = 1.3;

/// Places card `index`'s thumbnails where its animation has it now.
fn place_card(card: &mut Card, index: usize, context: &PlaceContext) {
  let PlaceContext {
    camera,
    fade,
    chrome: _,
    overlays: _,
    active: _,
    riding: _,
    presence,
    view,
    zoom_card,
    lifted,
    entrance,
    lean_degrees,
  } = context;
  let (appear, pop) = entrance
    .map_or((1.0, 1.0), |(entrance, elapsed)| {
      entrance.appear(index, elapsed)
    });
  let mut placement = card.placement();
  placement.scale *= pop;
  placement.opacity *= appear;
  let metrics = card.metrics;
  let rect = camera.apply(&placement.rect(&metrics));
  let is_visible = rect.intersect(view).is_some();
  let shows_windows = is_visible && *lifted != Some(index);
  card.set_tilt(card_tilt(card, &rect, *lean_degrees, view));

  // Only the zoomed card has windows on screen to zoom from or into. It
  // shows at full strength while it does, so its windows can't dim in or
  // out of their real ones.
  let (openness, alpha) = if *zoom_card == Some(index) {
    (
      *fade,
      placement.opacity + (1.0 - placement.opacity) * (1.0 - fade),
    )
  } else {
    (1.0, placement.opacity)
  };
  let alpha = alpha * presence * card.arrival.value;

  for preview in &mut card.previews {
    let dest = camera.apply(&placement.map(&metrics, &preview.tile.rect));
    if shows_windows {
      preview.place_faded(
        &dest,
        view,
        preview.zoomed_opacity(openness) * alpha,
        context.overlays_of(index, preview.hwnd),
      );
    } else {
      preview.hide();
    }
  }

  for bar in &mut card.tab_bars {
    // Faded with its stack's shown window.
    let opacity = card
      .previews
      .iter()
      .find(|preview| preview.hwnd == bar.frame.anchor)
      .map_or(1.0, |preview| preview.zoomed_opacity(openness));
    let dest = camera.apply(&placement.map(&metrics, &bar.rect));

    if shows_windows {
      bar.picture.place(&dest, view, opacity * alpha);
    } else {
      bar.picture.hide();
    }
  }

  if is_visible {
    let picture = camera.apply(&picture_rect(&metrics, &placement));
    card.picture.place(&picture, view, fade * alpha);
  } else {
    card.picture.hide();
  }
}

/// What a screen shows: its monitor's part of the frame, with what every
/// screen shares.
struct ScreenFrame {
  /// Its monitor's ID.
  id: u128,

  /// Working area of the monitor, which the cards show.
  rect: Rect,

  /// Bounds of the monitor, which its overview window covers.
  bounds: Rect,

  scale_factor: f32,
  workspaces: Vec<OverviewWorkspace>,
  focused_window: Option<isize>,
  style: OverviewStyle,
}

impl ScreenFrame {
  fn new(screen: &OverviewScreen, frame: &OverviewFrame) -> Self {
    Self {
      id: screen.id,
      rect: screen.rect.clone(),
      bounds: screen.bounds.clone(),
      scale_factor: screen.scale_factor,
      workspaces: screen.workspaces.clone(),
      focused_window: frame.focused_window,
      style: frame.style.clone(),
    }
  }
}

/// One monitor's overview: a full-screen window of its own, showing the
/// monitor's workspaces.
#[allow(clippy::struct_excessive_bools)]
struct Screen {
  hwnd: HWND,

  /// What is shown, or `None` while hidden.
  frame: Option<ScreenFrame>,

  /// The interaction as this screen shows it.
  focus: ScreenFocus,

  metrics: CardMetrics,

  /// Layout the cards are drawn for.
  drawn_for: OverviewLayoutMode,

  /// Layout whose thumbnails are registered, if any are.
  registered_for: Option<OverviewLayoutMode>,

  /// What an open left to register after the shown workspace's previews,
  /// bottom to top, a few steps a frame from its second on.
  pending_registration: VecDeque<Registration>,

  /// The scene window picked to close on, registered above everything
  /// else so it flies home over the windows around it.
  raised: Option<isize>,

  /// ID of the last registration of its thumbnails, unique across
  /// screens. Each registration leaves them above anything registered on
  /// it before.
  registration: u64,

  /// Bounds of the monitor its window covers, in screen coordinates.
  area: RectF,

  /// Working area of the monitor, which the cards show, in screen
  /// coordinates.
  work: RectF,

  backdrop: Option<OverviewBackdrop>,

  cards: Vec<Card>,

  /// Each workspace's windows shown on their own, in the activities.
  scenes: Vec<Scene>,

  /// Borders drawn around the scenes' windows that show none of their
  /// own.
  scene_borders: SceneBorders,

  /// Titles and app icons on the exposé's windows.
  scene_badges: SceneBadges,

  /// Where the activities show the selected workspace large.
  scene_area: RectF,

  /// Where the layout puts each card, before it lifts, leans or dims.
  card_targets: Vec<Placement>,

  /// Cursor position over it, in its client coordinates.
  pointer: Option<(f32, f32)>,

  /// Cards popping in on open, and when it opened, while they do.
  entrance: Option<(Entrance, Instant)>,

  /// Workspace whose scene its windows were last pointed at, to fly a
  /// newly selected one's out of its card.
  scene_shown: Option<usize>,

  /// Name of the workspace whose room a search's matches from every
  /// workspace gather in, while they do (`expose.search_scope: all`).
  gather_home: Option<String>,

  /// The search's query and matches as last laid out, to move what a
  /// change to them moves at the search's pace.
  laid_out_search: (String, Vec<isize>),

  /// Whether a pick was sent, after which a workspace shown anew shows in
  /// its scene at once rather than flying out of its card, for the zoom
  /// into it to set off from there.
  is_picked: bool,

  /// Pictures of cards no longer shown, kept for reuse.
  spare: Vec<Picture>,

  /// Cards' pictures as the last open left them, by workspace name, for
  /// the next open to show again without drawing them anew.
  kept: Vec<KeptCard>,

  /// `None` if their pictures couldn't be created.
  overlays: Option<Overlays>,

  /// The selection's glow, ripples and sparks; `None` if their pictures
  /// couldn't be created.
  effects: Option<Effects>,

  /// The search line, what it was drawn as (with the shortcuts chip
  /// ringed or not), and where its controls are in it.
  search: Option<Picture>,
  search_drawn: Option<(SearchField, bool)>,
  search_controls: Option<SearchControls>,
  search_y: Spring,

  /// The search box shown during a search, what it was drawn as (with
  /// the icons it had), where its rows are in it, where its top heads,
  /// and how far it is faded in.
  spotlight: Option<Picture>,
  spotlight_drawn: Option<(SearchField, u64)>,
  spotlight_rows: Vec<(Rect, isize)>,
  spotlight_y: Spring,
  spotlight_alpha: Spring,

  /// How strongly windows' border and backdrop overlays show: not while
  /// a zoom moves them, fading in once it rests.
  overlays_alpha: Spring,

  /// Workspace the last zoom zoomed out of or into, whose windows'
  /// overlays show in full through it and after, while the others fade
  /// in.
  zoomed: Option<usize>,

  /// How strongly its own drawing (the search, highlights, names) shows
  /// once a pick is sent: it goes at once, not over the zoom into it.
  dismiss: Spring,

  /// Card a sent pick lands on, while the WM carries it out.
  picked_card: Option<usize>,

  /// The sheet of keyboard shortcuts, what it lists while open, and how
  /// far it is faded in.
  sheet: Option<Picture>,
  sheet_drawn: Option<Vec<ShortcutGroup>>,
  sheet_alpha: Spring,

  /// The settings panel, what it shows while open and where its parts
  /// went, the first line of its list shown, and how far it is faded in.
  settings_panel: Option<Picture>,
  settings_drawn: Option<(SettingsFocus, SettingsLayout)>,
  settings_first: usize,
  settings_alpha: Spring,

  /// Thumbnails replaced by a new registration, kept up until the next
  /// placement puts their replacements where they are.
  retired: Vec<Thumbnail>,

  /// The stack's pan along the strip of the card it was last laid out
  /// on, in card units at scale 1, as left after keeping what is picked
  /// in view.
  pan: Option<(usize, f32)>,

  /// How far the stack is scrolled past the selected workspace, toward
  /// the next for a positive one, in workspaces; and when the wheel last
  /// turned, to settle once it rests.
  scroll: f32,
  scrolled_at: Option<Instant>,

  /// Where the shown workspace's windows show once settled, first to
  /// last, for the arrows to go between them.
  nav: Vec<(isize, RectF)>,

  /// Columns of its grid of workspaces, for the arrows to go up and down
  /// them; `None` outside a grid.
  grid_columns: Option<usize>,

  /// The zoom out on open or into a card on close, and when it started,
  /// while it runs.
  zoom: Option<(Zoom, Instant)>,

  /// When the frame being drawn shows.
  frame_time: FrameTime,

  /// Whether something changed that the next tick has to place.
  is_dirty: bool,

  /// Whether a highlight was still gliding when last placed.
  is_gliding: bool,

  /// Its cards drawn plainly, as from opening until the zoom lands:
  /// drawing them in full would hold up the zoom's first frame.
  plain_cards: bool,

  /// Whether cards are left to draw in full, a few a frame, so the
  /// frame the zoom lands on isn't held up drawing them all.
  cards_behind: bool,

  is_tracking_leave: bool,

  /// Bumped as window icons arrive.
  icons: u64,

  /// Where its pictures say an icon arrived.
  notify: (HWND, u32),
}

impl Drop for Screen {
  fn drop(&mut self) {
    // Its thumbnails, their tree and its backdrop go before the window
    // they are on.
    self.unregister_thumbnails();
    self.retired.clear();
    thumbnail::forget_host(self.hwnd);
    self.backdrop = None;

    // SAFETY: Created in `Screen::new` on this thread and destroyed once.
    unsafe {
      let _ = DestroyWindow(self.hwnd);
    }
  }
}

/// The overview, owned by its thread: a screen per monitor, and what the
/// user does across them.
/// A window asked to close from the overview, where it showed then, on
/// which monitor's screen.
struct Closing {
  hwnd: isize,
  monitor: u128,
  rect: RectF,
  asked: Instant,
}

/// How long a window asked to close may take before it no longer puffs
/// away once gone.
const CLOSE_PATIENCE: Duration = Duration::from_secs(10);

struct Overview {
  /// The message-only window the WM posts to.
  control: HWND,

  on_action: ActionCallback,
  session: u64,

  /// What is shown, or `None` while hidden.
  frame: Option<OverviewFrame>,

  /// Every screen's workspaces, as the interaction indexes them.
  workspaces: Vec<OverviewWorkspace>,

  interaction: Interaction,

  /// A screen per monitor of the frame, in its order. Kept hidden while
  /// closed, for the next open.
  screens: Vec<Screen>,

  ghost: Option<Ghost>,

  /// Ghosts let go of, flying into their cards, each with the screen it
  /// shows on.
  landing: Vec<(Ghost, usize)>,

  /// Windows asked to close, until they are gone and puff away.
  closing: Vec<Closing>,

  /// Cursor position at open, in screen coordinates. Windows sends a
  /// mouse move when a window appears under a still cursor, which must
  /// not count as hovering.
  open_cursor: (i32, i32),

  last_tick: Instant,

  /// When the overview started opening, until its first frame shows.
  first_frame: Option<Instant>,

  /// Ticks since the last open, up to [`LOGGED_OPEN_TICKS`].
  ticks_since_open: u32,

  /// Timing of the open or close under way, while `GLAZEWM_PERF` is set.
  motion: Option<MotionStats>,

  /// Whether the last tick left something moving, so the next is meant
  /// to come a frame later.
  is_animating: bool,

  /// Set once a pick or cancel is sent, after which input is ignored
  /// until the WM closes the overview.
  is_done: bool,

  /// A pick sent to the WM, and when, whose zoom waits for the WM to have
  /// carried it out: until then, where its windows land isn't known, e.g.
  /// while a strip scrolls the picked window into view.
  pending_pick: Option<(OverviewAction, Instant)>,

  /// What is picked as last told to the WM, whose keybindings act on it.
  sent_pick: Option<OverviewPick>,

  /// Layout the settings panel lists the settings of, as last told to the
  /// WM, which fills it; `None` while it is closed.
  sent_settings: Option<usize>,

  /// Paces animation frames to the focused monitor.
  vsync: Option<DxgiVsyncWaiter>,
  /// When the frames waited for happen, which animations step by: the
  /// time between wake-ups for them varies, so stepped by that the zoom
  /// advances unevenly.
  clock: FrameClock,
}

impl Overview {
  fn new(control: HWND, on_action: ActionCallback) -> Self {
    Self {
      control,
      on_action,
      session: 0,
      frame: None,
      workspaces: Vec::new(),
      interaction: Interaction::new(
        &[],
        OverviewLayoutMode::default(),
        0.0,
      ),
      screens: Vec::new(),
      ghost: None,
      landing: Vec::new(),
      closing: Vec::new(),
      open_cursor: (0, 0),
      last_tick: Instant::now(),
      first_frame: None,
      ticks_since_open: 0,
      motion: None,
      is_animating: false,
      is_done: false,
      pending_pick: None,
      sent_pick: None,
      sent_settings: None,
      vsync: None,
      clock: FrameClock::new(FrameClock::DEFAULT_PERIOD),
    }
  }

  /// Shows `frame` as session `session` and takes the foreground.
  fn open(
    &mut self,
    session: u64,
    frame: OverviewFrame,
    layout: OverviewLayoutMode,
  ) {
    tracing::debug!("Overview opening, session {session}.");
    let opening = Instant::now();
    let mut times = StepTimes::start();
    self.close();
    self.session = session;
    self.is_done = false;

    let focused = frame
      .screens
      .iter()
      .position(|screen| screen.is_focused)
      .unwrap_or(0);
    let scale_factor = frame
      .screens
      .get(focused)
      .map_or(1.0, |screen| screen.scale_factor);

    self.workspaces = all_workspaces(&frame.screens);
    self.interaction =
      Interaction::new(&frame.screens, layout, 6.0 * scale_factor);
    self
      .interaction
      .digit_workspaces
      .clone_from(&frame.digit_workspaces);
    self.interaction.layouts.clone_from(&frame.style.layouts);
    self.interaction.sync_settings(frame.settings.clone());
    self.sent_settings = None;
    self.interaction.opened_on(WmFocus::of(&frame));
    // E.g. the `Alt` of an `Alt` + `W` that opened it.
    self.interaction.opened_holding(held_modifier());
    // The WM's keybindings act on its focus until something is picked.
    self.sent_pick = self.interaction.pick(&self.workspaces);

    times.step("close");
    if let Err(err) = self.ensure_screens(frame.screens.len()) {
      tracing::warn!("Failed to open the overview: {err}");
      self.send(OverviewAction::Cancel);
      (self.on_action)(self.session, OverviewAction::Hidden);
      return;
    }

    times.step("windows");
    window_icons::forget_closed();

    let animate = frame.style.open_duration_ms > 0
      && frame.style.zoom_style_of(layout).0 != OverviewZoomStyle::None;
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let focus = self.interaction.focus(index, &self.workspaces);
      screen.open(
        ScreenFrame::new(&frame.screens[index], &frame),
        focus,
        animate,
      );
    }
    times.step("screens");
    self.show_screens();
    times.step("show");
    self.frame = Some(frame);
    self.after_layout();
    self.last_tick = Instant::now();
    self.open_cursor = cursor_position();

    let Some(foreground) = self.screens.get(focused).map(|s| s.hwnd)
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
        "Overview could not take the foreground; closing it."
      );
      self.send(OverviewAction::Cancel);
      self.close();
      return;
    }

    times.step("foreground");
    let monitor = DxgiVsyncWaiter::window_monitor(foreground);
    self.vsync = DxgiVsyncWaiter::for_monitor(monitor).ok();
    self.clock.reset(
      self
        .vsync
        .as_ref()
        .map_or(FrameClock::DEFAULT_PERIOD, |waiter| {
          Duration::from_micros(waiter.frame_period_us())
        }),
    );

    // Timed from here rather than from each screen's `open`, so setting
    // every screen up doesn't eat into the zoom: its first frame shows
    // it barely open, on every monitor alike.
    let started = Instant::now();
    for screen in &mut self.screens {
      screen.start_clocks(started);
    }
    self.last_tick = started;
    self.is_animating = false;
    times.step("vsync");
    tracing::debug!(
      "Overview set up in {:.1} ms: {}.",
      started.saturating_duration_since(opening).as_secs_f64() * 1000.0,
      times.summary()
    );
    self.first_frame = Some(opening);
    self.ticks_since_open = 0;
    self.start_motion("open", opening);
  }

  /// Shows every screen, once the captures of the windows they zoom out
  /// of show, or [`FIRST_FRAMES_WAIT`] passed.
  fn show_screens(&self) {
    let missing = thumbnail::wait_for_first_frames(FIRST_FRAMES_WAIT);
    if missing > 0 {
      tracing::debug!(
        "Overview opens with {missing} windows not captured yet."
      );
    }
    for screen in &self.screens {
      screen.show();
    }
  }

  /// Starts timing a motion from `at`, if profiling, logging the one
  /// before if it hadn't ended.
  fn start_motion(&mut self, label: &'static str, at: Instant) {
    if let Some(motion) = self.motion.take() {
      tracing::info!(target: crate::perf::LOG_TARGET, "{}", motion.summary());
    }
    if crate::perf::is_enabled() {
      self.motion = Some(MotionStats::new(label, at, self.clock.period()));
    }
  }

  /// Shows a new `frame` in the open overview, keeping the selection.
  ///
  /// Screens follow their monitors: one that came gets a screen of its
  /// own, shown at once, and one that went takes its screen with it.
  fn update(&mut self, frame: OverviewFrame) {
    if self.frame.is_none() {
      return;
    }
    let mut times = StepTimes::start();

    let old = std::mem::replace(
      &mut self.workspaces,
      all_workspaces(&frame.screens),
    );
    self.interaction.sync(&old, &frame.screens);
    self
      .interaction
      .digit_workspaces
      .clone_from(&frame.digit_workspaces);
    self.interaction.layouts.clone_from(&frame.style.layouts);
    self.interaction.layout =
      self.interaction.layout.refreshed(&frame.style.layouts);
    self.interaction.sync_settings(frame.settings.clone());
    self.interaction.wm_focus = WmFocus::of(&frame);

    let mut old_screens = std::mem::take(&mut self.screens);
    for screen in &frame.screens {
      let position = old_screens
        .iter()
        .position(|old| old.id() == Some(screen.id));

      match position.map(|position| old_screens.swap_remove(position)) {
        Some(screen) => self.screens.push(screen),
        None => match Screen::new((self.control, WM_ICON_READY)) {
          Ok(screen) => self.screens.push(screen),
          Err(err) => {
            tracing::warn!("Failed to add an overview screen: {err}");
            self.close();
            self.send(OverviewAction::Cancel);
            return;
          }
        },
      }
    }

    times.step("interaction");
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let focus = self.interaction.focus(index, &self.workspaces);
      let screen_frame = ScreenFrame::new(&frame.screens[index], &frame);

      if screen.frame.is_some() {
        screen.update(screen_frame, focus);
      } else {
        screen.open(screen_frame, focus, false);
      }
    }
    times.step("screens");

    if let (Some(old), Some(ghost)) = (&self.frame, &mut self.ghost) {
      if old.style != frame.style {
        ghost.forget_drawn();
      }
    }
    self.frame = Some(frame);
    self.after_layout();
    self.puff_closed();
    self.sync_pick();
    times.step("pick");
    self.sync_settings();
    times.step("settings");
    tracing::debug!("Overview updated: {}.", times.summary());
  }

  /// Remembers where window `hwnd`, asked to close, shows now, to puff it
  /// away there once it is gone.
  fn note_closing(&mut self, hwnd: isize) {
    let shown = self.screens.iter().find_map(|screen| {
      Some((screen.id()?, screen.shown_window_rect(hwnd)?))
    });
    if let Some((monitor, rect)) = shown {
      self.closing.retain(|closing| closing.hwnd != hwnd);
      self.closing.push(Closing {
        hwnd,
        monitor,
        rect,
        asked: Instant::now(),
      });
    }
  }

  /// Puffs away the windows asked to close that are gone, and forgets
  /// those still there after `CLOSE_PATIENCE`, e.g. still asking whether
  /// to save.
  fn puff_closed(&mut self) {
    let workspaces = &self.workspaces;
    let is_gone = |hwnd: isize| {
      !workspaces
        .iter()
        .any(|workspace| workspace.window(hwnd).is_some())
    };

    let (gone, waiting) = std::mem::take(&mut self.closing)
      .into_iter()
      .partition::<Vec<_>, _>(|closing| is_gone(closing.hwnd));
    self.closing = waiting
      .into_iter()
      .filter(|closing| closing.asked.elapsed() < CLOSE_PATIENCE)
      .collect();

    for closing in gone {
      let screen = self
        .screens
        .iter_mut()
        .find(|screen| screen.id() == Some(closing.monitor));
      if let Some(screen) = screen {
        screen.puff(closing.rect);
      }
    }
  }

  /// Hides the overview, keeping its screens for the next open, and tells
  /// the WM it did.
  fn close(&mut self) {
    if self.frame.is_none() {
      return;
    }
    let openness = self
      .screens
      .iter()
      .filter(|screen| screen.is_closing())
      .map(Screen::openness)
      .fold(None, |lowest: Option<f32>, openness| {
        Some(lowest.map_or(openness, |lowest| lowest.min(openness)))
      });
    tracing::debug!(
      "Overview closed; zoom into the pick at openness {openness:?}."
    );
    self.frame = None;

    for screen in &mut self.screens {
      screen.close();
    }

    // SAFETY: No preconditions.
    unsafe {
      let _ = ReleaseCapture();
    }

    self.ghost = None;
    self.landing.clear();
    self.closing.clear();
    self.pending_pick = None;
    self.vsync = None;
    (self.on_action)(self.session, OverviewAction::Hidden);
  }

  /// Keeps a screen per monitor: as many as `count`.
  fn ensure_screens(&mut self, count: usize) -> crate::Result<()> {
    self.screens.truncate(count);
    while self.screens.len() < count {
      self
        .screens
        .push(Screen::new((self.control, WM_ICON_READY))?);
    }
    Ok(())
  }

  /// Tells the interaction what the screens laid out, and moves the
  /// floating window along.
  fn after_layout(&mut self) {
    if let Some(screen) = self.screens.get(self.interaction.active) {
      self.interaction.nav.clone_from(&screen.nav);
      self.interaction.grid_columns = screen.grid_columns;
    }

    self.sync_ghost();
  }

  /// Shows on each screen what the interaction has it show now.
  fn refocus(&mut self) {
    for (index, screen) in self.screens.iter_mut().enumerate() {
      screen.focus = self.interaction.focus(index, &self.workspaces);
    }
  }

  /// Creates, moves or drops the floating window's picture.
  fn sync_ghost(&mut self) {
    let floating = self.interaction.floating();
    let host = self.ghost_host();

    if self.ghost.as_ref().map(|ghost| ghost.hwnd) != floating {
      self.ghost = floating.zip(host).and_then(|(hwnd, host)| {
        let grabbed = self.interaction.drag.map(|drag| drag.position);
        Ghost::new(hwnd, grabbed, &self.screens[host])
      });
    }

    let (Some(ghost), Some(host)) = (&mut self.ghost, host) else {
      return;
    };
    let screen = &self.screens[host];
    ghost.host_on(screen);

    match self.interaction.drag {
      Some(drag) => ghost.follow(drag.position),
      None => ghost.park(screen),
    }

    let title = self
      .workspaces
      .iter()
      .find_map(|workspace| workspace.window(ghost.hwnd))
      .map(crate::OverviewWindow::display_title);
    if let (Some(title), Some(style)) = (title, screen.style()) {
      ghost.draw(
        &title,
        screen.metrics.scale_factor,
        style,
        screen.notify,
      );
    }
  }

  /// Flies `ghost`, let go of, into the card its window lands on: where
  /// `action` moves or places it, or else back where it came from.
  fn land(&mut self, mut ghost: Ghost, action: Option<&OverviewAction>) {
    let moved_to = match action {
      Some(
        OverviewAction::MoveWindow {
          hwnd,
          workspace,
          monitor,
        }
        | OverviewAction::PlaceWindow {
          hwnd,
          workspace,
          monitor,
          ..
        },
      ) if *hwnd == ghost.hwnd => self
        .screens
        .iter()
        .position(|screen| screen.id() == Some(*monitor))
        .and_then(|index| {
          self.screens[index]
            .workspaces()
            .iter()
            .position(|candidate| candidate.name == *workspace)
            .map(|card| (index, card))
        }),
      _ => None,
    };
    let came_from = || {
      self.screens.iter().enumerate().find_map(|(index, screen)| {
        screen
          .workspaces()
          .iter()
          .position(|workspace| workspace.window(ghost.hwnd).is_some())
          .map(|card| (index, card))
      })
    };

    let Some((index, card)) = moved_to.or_else(came_from) else {
      return;
    };
    let screen = &self.screens[index];
    let Some(rect) = screen.landing_rect(card) else {
      return;
    };

    ghost.host_on(screen);
    ghost.land(&rect.translate(screen.area.x, screen.area.y), screen);
    self.landing.push((ghost, index));
    if moved_to.is_some() {
      self.screens[index].celebrate(card);
    }
  }

  /// Screen the floating window shows on: the one it is dragged over, or
  /// else the one with the keyboard.
  fn ghost_host(&self) -> Option<usize> {
    let dragged_over = self
      .interaction
      .drag
      .and_then(|drag| self.locate(drag.position))
      .map(|(screen, _)| screen);

    dragged_over
      .or(Some(self.interaction.active))
      .filter(|screen| *screen < self.screens.len())
  }

  /// Whether a screen is zooming into the picked workspace.
  fn is_closing(&self) -> bool {
    self.screens.iter().any(Screen::is_closing)
  }

  /// Zooms each screen into what it closes on for `action`: the picked
  /// workspace on the screen it was picked on, and the displayed one on
  /// the others. Once the zooms end, the overview hides, by when the WM
  /// has those windows in place behind it.
  ///
  /// Without a close duration, or a card to zoom into on the screen of the
  /// pick, the overview stays up until the WM hides it once focus has
  /// moved on.
  fn start_closing(&mut self, action: &OverviewAction) {
    self.start_motion("close", Instant::now());
    let duration = self
      .frame
      .as_ref()
      .filter(|frame| {
        frame.style.zoom_style_of(self.interaction.layout).0
          != OverviewZoomStyle::None
      })
      .map_or(0, |frame| frame.style.close_duration_ms);
    let cards = (0..self.screens.len())
      .map(|index| self.closing_card(index, action))
      .collect::<Vec<_>>();

    if duration == 0 {
      tracing::debug!("Overview closing without a zoom for {action:?}.");
      for (screen, card) in self.screens.iter().zip(&cards) {
        if let Some(card) = card {
          screen.celebrate_exit(*card, Duration::ZERO);
        }
      }
      return;
    }

    tracing::debug!(
      "Overview zooming into cards {cards:?} over {duration}ms for \
       {action:?}."
    );

    // The scenes zoom into the picked workspace's own windows, so they
    // show it first.
    for (index, card) in cards.iter().enumerate() {
      let start = self.interaction.first_card(index);
      if let (Some(card), Some(start)) = (card, start) {
        self.interaction.show(start + card);
      }
    }

    for (index, (screen, card)) in
      self.screens.iter_mut().zip(cards).enumerate()
    {
      let focus = self.interaction.focus(index, &self.workspaces);
      match card {
        Some(card) => screen.start_closing(card, focus, duration),
        None => screen.focus = focus,
      }
    }
  }

  /// Card screen `index` zooms into when the overview closes for
  /// `action`.
  fn closing_card(
    &self,
    index: usize,
    action: &OverviewAction,
  ) -> Option<usize> {
    let screen = self.screens.get(index)?;
    let id = screen.id()?;
    let workspaces = screen.workspaces();

    match action {
      OverviewAction::FocusWindow { hwnd, monitor } if *monitor == id => {
        workspaces
          .iter()
          .position(|workspace| workspace.window(*hwnd).is_some())
      }
      OverviewAction::FocusWorkspace { name, monitor }
        if *monitor == id =>
      {
        workspaces
          .iter()
          .position(|workspace| workspace.name == *name)
      }
      OverviewAction::FocusWindow { .. }
      | OverviewAction::FocusWorkspace { .. }
      | OverviewAction::Cancel => workspaces
        .iter()
        .position(|workspace| workspace.is_displayed),
      _ => None,
    }
  }

  /// Records a wake-up for a vblank at `wake`, the first after an open
  /// being when its first frame shows.
  fn note_vblank(&mut self, wake: Instant) {
    self.clock.note_vblank(wake);
    if let Some(motion) = &mut self.motion {
      motion.shown(wake);
    }
    if let Some(opening) = self.first_frame.take() {
      tracing::debug!(
        "Overview's first frame shown {:.1} ms after the open.",
        wake.saturating_duration_since(opening).as_secs_f64() * 1000.0
      );
    }
  }

  /// Steps animations and places everything, timing it while an open or
  /// close is. Returns whether anything is still moving.
  fn tick(&mut self) -> bool {
    let started = Instant::now();
    let was_animating = self.is_animating;
    let since_last = started.saturating_duration_since(self.last_tick);
    overview_visuals::take_show_cost();
    let is_moving = self.step_frame();
    let work = started.elapsed();
    let (placed, placing) = overview_visuals::take_show_cost();

    if self.ticks_since_open < LOGGED_OPEN_TICKS && self.frame.is_some() {
      self.ticks_since_open += 1;
      tracing::debug!(
        "Overview frame {} after the open: {:.1} ms of work, {placed} \
         visuals placed in {:.1} ms.",
        self.ticks_since_open,
        work.as_secs_f64() * 1000.0,
        placing.as_secs_f64() * 1000.0
      );
    } else if self.frame.is_some() && work > self.clock.period() / 2 {
      tracing::debug!(
        "Overview frame took {:.1} ms of work, {placed} visuals placed in \
         {:.1} ms.",
        work.as_secs_f64() * 1000.0,
        placing.as_secs_f64() * 1000.0
      );
    }

    if let Some(motion) = &mut self.motion {
      motion.frame(started.elapsed(), was_animating.then_some(since_last));
    }
    if !is_moving {
      if let Some(motion) = self.motion.take() {
        tracing::info!(target: crate::perf::LOG_TARGET, "{}", motion.summary());
      }
    }
    is_moving
  }

  /// Steps animations and places everything. Returns whether anything is
  /// still moving.
  fn step_frame(&mut self) -> bool {
    if self.frame.is_none() {
      return false;
    }

    // The wall clock for a step nothing was waited for, e.g. the first
    // after input.
    let now = Instant::now();
    let now = self.clock.vblank_at(now).unwrap_or(now);
    let since_last = now.saturating_duration_since(self.last_tick);
    // Only between frames of an animation: a tick on input after a pause
    // comes as late as the pause is long.
    if self.is_animating && since_last > self.clock.period().mul_f32(1.5) {
      tracing::debug!(
        "Overview missed a frame: {:.1} ms since the last.",
        since_last.as_secs_f64() * 1000.0
      );
    }
    let dt = since_last.as_secs_f32().min(1.0 / 30.0);
    self.last_tick = self.last_tick.max(now);

    // The WM hasn't carried out the pick in time: zoom anyway, so the
    // overview still closes.
    let overdue = self
      .pending_pick
      .take_if(|(_, picked)| picked.elapsed() >= PICK_TIMEOUT);
    if let Some((action, _)) = overdue {
      tracing::debug!("Overview pick timed out waiting for the WM.");
      self.start_closing(&action);
      self.after_input(None);
    }

    let was_closing = self.is_closing();
    let mut is_moving = self.pending_pick.is_some();
    for screen in &mut self.screens {
      is_moving |= screen.tick(dt, now);
    }

    if was_closing
      && self
        .screens
        .iter()
        .all(|screen| !screen.is_closing() || screen.is_zoomed_in())
    {
      tracing::debug!("Overview zoom ended; hiding.");
      self.close();
      return false;
    }

    let host = self.ghost_host();
    if let (Some(ghost), Some(host)) = (&mut self.ghost, host) {
      is_moving |= ghost.step(dt);
      ghost.place(&self.screens[host]);
    }

    for (ghost, host) in &mut self.landing {
      if let Some(screen) = self.screens.get(*host) {
        // Kept above the screen's thumbnails as the move registers them
        // anew.
        ghost.host_on(screen);
        is_moving |= ghost.step(dt);
        ghost.place(screen);
      }
    }
    let screens = self.screens.len();
    self
      .landing
      .retain(|(ghost, host)| !ghost.has_landed() && *host < screens);

    is_moving
  }

  /// Screen whose window is `hwnd`.
  fn screen_of(&self, hwnd: HWND) -> Option<usize> {
    self.screens.iter().position(|screen| screen.hwnd == hwnd)
  }

  /// The screen at screen point `point`, and where on it.
  fn locate(&self, (x, y): (f32, f32)) -> Option<(usize, (f32, f32))> {
    self
      .screens
      .iter()
      .enumerate()
      .find(|(_, screen)| {
        screen.frame.is_some() && screen.area.contains(x, y)
      })
      .map(|(index, screen)| {
        (index, (x - screen.area.x, y - screen.area.y))
      })
  }

  /// What is under screen point `point`, as the interaction indexes it,
  /// and on which screen.
  fn hit(&self, point: (f32, f32)) -> (Option<usize>, Hit) {
    let Some((index, (x, y))) = self.locate(point) else {
      return (None, Hit::default());
    };

    let hit = self.screens[index].hit(x, y);
    let start = self.interaction.first_card(index).unwrap_or(0);

    (
      Some(index),
      Hit {
        workspace: hit.workspace.map(|workspace| start + workspace),
        ..hit
      },
    )
  }

  /// Screen point of `position` in window `hwnd`'s client area.
  #[allow(clippy::cast_precision_loss)]
  fn to_screen(
    &self,
    hwnd: HWND,
    (x, y): (i32, i32),
  ) -> Option<(f32, f32)> {
    let screen = &self.screens[self.screen_of(hwnd)?];
    Some((screen.area.x + x as f32, screen.area.y + y as f32))
  }

  /// Acts on what the user did, after the interaction state took it in.
  fn after_input(&mut self, action: Option<OverviewAction>) {
    if let Some(OverviewAction::CloseWindow(hwnd)) = action {
      self.note_closing(hwnd);
    }

    let floating = self.interaction.floating();
    let let_go = self.ghost.take_if(|ghost| Some(ghost.hwnd) != floating);
    if let Some(ghost) = let_go {
      self.land(ghost, action.as_ref());
    }

    if let Some(action) = action {
      let is_final = matches!(
        action,
        OverviewAction::FocusWindow { .. }
          | OverviewAction::FocusWorkspace { .. }
          | OverviewAction::Cancel
      );

      if is_final && !self.is_done {
        // Nothing moves for a cancel.
        if action == OverviewAction::Cancel {
          self.start_closing(&action);
        } else {
          tracing::debug!(
            "Overview picked {action:?}; waiting for the WM."
          );
          self.pending_pick = Some((action.clone(), Instant::now()));
          let cards = (0..self.screens.len())
            .map(|index| self.closing_card(index, &action))
            .collect::<Vec<_>>();
          for (screen, card) in self.screens.iter_mut().zip(cards) {
            screen.commit_pick(card);
          }
        }
      }
      self.send(action);
      self.is_done |= is_final;
    }

    self.refocus();
    for screen in &mut self.screens {
      screen.after_input();
    }
    if let Some(toward) = self.interaction.take_nudge() {
      if let Some(screen) = self.screens.get_mut(self.interaction.active) {
        screen.nudge(toward);
      }
    }
    self.after_layout();
    self.sync_pick();
    self.sync_settings();
  }

  fn send(&self, action: OverviewAction) {
    if !self.is_done {
      (self.on_action)(self.session, action);
    }
  }

  /// Tells the WM what is picked, if that changed: e.g. a window gone
  /// to, or a workspace whose window went away.
  fn sync_pick(&mut self) {
    let pick = self.interaction.pick(&self.workspaces);
    if pick != self.sent_pick {
      self.send(OverviewAction::Pick(pick.clone()));
      self.sent_pick = pick;
    }
  }

  /// Tells the WM which layout's settings the settings panel lists, if
  /// that changed: once it opens, goes on to another layout, or closes.
  fn sync_settings(&mut self) {
    let layout = self.interaction.settings_layout();
    if layout != self.sent_settings {
      let action = match layout {
        Some(layout) => OverviewSettingsAction::Show { layout },
        None => OverviewSettingsAction::Close,
      };
      self.send(OverviewAction::Settings(action));
      self.sent_settings = layout;
    }
  }

  fn on_key(&mut self, key: Key) {
    let action = self.interaction.key(key, &self.workspaces);
    self.after_input(action);
  }

  /// Handles key message `msg` for virtual key `wparam`. `None` leaves
  /// it its default handling.
  ///
  /// Modifiers alone drive hints, peeking, and picking on letting go of
  /// the one that opened the overview; `Win` keeps its default handling.
  /// A key pressed with `Alt` held types nothing: those that aren't the
  /// overview's keep their default handling too, e.g. `Alt` + `F4`.
  fn on_key_message(
    &mut self,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> Option<LRESULT> {
    #[allow(clippy::cast_possible_truncation)]
    let vk = VIRTUAL_KEY(wparam.0 as u16);
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;

    if let Some(modifier) = to_modifier(vk) {
      // Bit 30 of `lparam` is set on a key down that repeats one held.
      let is_fresh = is_down && lparam.0 & (1 << 30) == 0;
      self.on_modifier(modifier, is_down, is_fresh);
      return (modifier != Modifier::Win).then_some(LRESULT(0));
    }
    if !is_down {
      return None;
    }

    let key = if msg == WM_KEYDOWN {
      to_key(vk, is_shifted(), is_ctrl_held())
    } else {
      Some(to_alt_key(vk, is_shifted())?)
    };
    if let Some(key) = key {
      self.on_key(key);
    }
    Some(LRESULT(0))
  }

  fn on_modifier(
    &mut self,
    modifier: Modifier,
    is_down: bool,
    is_fresh: bool,
  ) {
    let action = self.interaction.modifier(
      modifier,
      is_down,
      is_fresh,
      &self.workspaces,
    );
    self.after_input(action);
  }

  fn on_input(&mut self, input: &OverviewInput) {
    let action = self.interaction.input(input, &self.workspaces);
    self.after_input(action);
  }

  /// Switches to layout `index` of the style's, or cancels if it shows
  /// that already.
  fn on_toggle(&mut self, index: usize) {
    let Some(named) = self.interaction.layouts.get(index) else {
      return;
    };
    let layout = OverviewLayoutMode::new(index, named.layout);
    if self.interaction.layout.index == index {
      let cancel = self.interaction.cancel(&self.workspaces);
      self.after_input(Some(cancel));
    } else {
      self.interaction.layout = layout;
      self.after_input(None);
    }
  }

  fn on_mouse_move(
    &mut self,
    hwnd: HWND,
    position: (i32, i32),
    is_left_down: bool,
  ) {
    let Some(point) = self.to_screen(hwnd, position) else {
      return;
    };

    #[allow(clippy::cast_possible_truncation)]
    let rounded = (point.0.round() as i32, point.1.round() as i32);
    if rounded == self.open_cursor {
      return;
    }
    self.open_cursor = (i32::MIN, i32::MIN);

    if let Some(index) = self.screen_of(hwnd) {
      self.track_leave(index);
    }

    let (screen, hit) = self.hit(point);
    self.point_at(point);
    // The keyboard goes where the mouse is.
    let is_activated =
      screen.is_some_and(|screen| self.interaction.activate(screen));
    let was_dragging = self.interaction.drag.is_some();

    if self.interaction.mouse_move(point, hit, is_left_down)
      || is_activated
    {
      self.after_input(None);
    } else if was_dragging {
      self.sync_ghost();
    }
  }

  /// Tells each screen where the cursor is over it, at screen point
  /// `point`, for its hovered card to lean toward.
  fn point_at(&mut self, point: (f32, f32)) {
    let located = self.locate(point);
    for (index, screen) in self.screens.iter_mut().enumerate() {
      let pointer = located
        .filter(|(over, _)| *over == index)
        .map(|(_, local)| local);
      screen.point_at(pointer);
    }
  }

  /// Asks for `WM_MOUSELEAVE` once the cursor leaves screen `index`.
  fn track_leave(&mut self, index: usize) {
    let screen = &mut self.screens[index];
    if screen.is_tracking_leave {
      return;
    }

    let mut track = TRACKMOUSEEVENT {
      cbSize: u32::try_from(std::mem::size_of::<TRACKMOUSEEVENT>())
        .unwrap_or_default(),
      dwFlags: TME_LEAVE,
      hwndTrack: screen.hwnd,
      dwHoverTime: 0,
    };
    // SAFETY: `track` outlives the call.
    screen.is_tracking_leave =
      unsafe { TrackMouseEvent(&raw mut track) }.is_ok();
  }

  fn on_mouse_leave(&mut self, hwnd: HWND) {
    let Some(index) = self.screen_of(hwnd) else {
      return;
    };
    self.screens[index].is_tracking_leave = false;
    self.screens[index].point_at(None);

    // The cursor may already be over another screen.
    let cards =
      self.interaction.screens.get(index).map(|s| s.cards.clone());
    let is_hovering_here = self
      .interaction
      .hover
      .zip(cards)
      .is_some_and(|(hover, cards)| cards.contains(&hover));

    if is_hovering_here {
      self.interaction.mouse_leave();
      self.after_input(None);
    }
  }

  fn on_left_down(&mut self, hwnd: HWND, position: (i32, i32)) {
    let Some(point) = self.to_screen(hwnd, position) else {
      return;
    };
    let (screen, hit) = self.hit(point);
    self.interaction.mouse_down(point, hit);
    self.after_input(None);

    let card = screen.zip(hit.workspace).filter(|_| hit.control.is_none());
    if let Some((screen, workspace)) = card {
      let start = self.interaction.first_card(screen).unwrap_or(0);
      self.screens[screen].ripple(workspace - start);
    }

    // SAFETY: `hwnd` is one of the overview's windows, on this thread.
    unsafe {
      SetCapture(hwnd);
    }
  }

  fn on_left_up(&mut self) {
    // SAFETY: No preconditions.
    unsafe {
      let _ = ReleaseCapture();
    }

    let action = self.interaction.mouse_up(&self.workspaces);
    self.after_input(action);
  }

  fn on_middle_down(&mut self, hwnd: HWND, position: (i32, i32)) {
    let Some(point) = self.to_screen(hwnd, position) else {
      return;
    };
    let (_, hit) = self.hit(point);
    let action = self.interaction.middle_click(hit);
    self.after_input(action);
  }

  /// Goes through the workspaces of the screen at screen point `point`
  /// by `delta` wheel units: scrolling the stack, a notch
  /// (`WHEEL_DELTA`) of them a workspace, so a touchpad glides it; in the
  /// other layouts, a workspace a turn.
  #[allow(clippy::cast_precision_loss)]
  fn on_wheel(&mut self, (x, y): (i32, i32), delta: f32) {
    if let Some((screen, point)) = self.locate((x as f32, y as f32)) {
      self.interaction.activate(screen);

      // Over the settings panel, it goes through the settings.
      if self.screens[screen].is_on_settings(point.0, point.1) {
        self.interaction.wheel_settings(delta < 0.0);
        self.after_input(None);
        return;
      }
    }

    let active = self.interaction.active;
    let Some(screen) = self
      .screens
      .get_mut(active)
      .filter(|screen| screen.scrolls_smoothly())
    else {
      self.interaction.wheel(delta < 0.0, &self.workspaces);
      self.after_input(None);
      return;
    };

    // Turned down, toward the next workspace.
    let mut step = screen.scroll_by(-delta / WHEEL_DELTA as f32);
    while let Some(is_down) = step {
      let selected =
        |interaction: &Interaction, workspaces: &[OverviewWorkspace]| {
          interaction.focus(active, workspaces).selected
        };
      let before = selected(&self.interaction, &self.workspaces);
      self.interaction.wheel(is_down, &self.workspaces);
      let is_selected =
        selected(&self.interaction, &self.workspaces) != before;
      self.after_input(None);

      let Some(screen) = self.screens.get_mut(active) else {
        break;
      };
      screen.scrolled_onto(is_down, is_selected);
      step = screen.scroll_step().filter(|_| is_selected);
    }
    self.after_input(None);
  }

  /// Pans the strip shown on the screen at screen point `point` by
  /// `delta` wheel units, a notch (`WHEEL_DELTA`) of them half a monitor.
  #[allow(clippy::cast_precision_loss)]
  fn on_pan(&mut self, (x, y): (i32, i32), delta: f32) {
    if let Some((screen, _)) = self.locate((x as f32, y as f32)) {
      self.interaction.activate(screen);
    }

    self.interaction.pan();
    self.after_input(None);
    if let Some(screen) = self.screens.get_mut(self.interaction.active) {
      screen.pan_by(delta / WHEEL_DELTA as f32 * PAN_PER_NOTCH);
    }
  }

  /// Closes as the WM asks: zooming into the pick it carried out, whose
  /// windows the frame before shows where they landed, or else at once.
  fn on_hide(&mut self) {
    let pending = self.pending_pick.take();
    tracing::debug!(
      "Overview hide requested, {:?} after the pick.",
      pending.as_ref().map(|(_, picked)| picked.elapsed())
    );
    if let Some((action, _)) = pending {
      self.start_closing(&action);
      self.after_input(None);
    }

    // A closing overview hides itself once its zoom ends.
    if !self.is_closing() {
      tracing::debug!("Overview hiding at once, without a zoom.");
      self.close();
    }
  }

  /// Closes on losing the foreground to another window, unless it is
  /// closing on a pick, or waiting for the WM to carry one out.
  fn on_activate(&mut self, wparam: WPARAM, lparam: LPARAM) {
    // The low word of `wparam` is the activation state, and `lparam`
    // the window being activated. After a pick, the window it zooms
    // into has just been focused.
    let is_to_own = self.screen_of(HWND(lparam.0)).is_some();
    tracing::debug!(
      "Overview activation {:#x} (to own: {is_to_own}, closing: {}, \
       pick pending: {}).",
      wparam.0 & 0xffff,
      self.is_closing(),
      self.pending_pick.is_some()
    );

    if (wparam.0 & 0xffff) == WA_INACTIVE as usize
      && !is_to_own
      && self.frame.is_some()
      && !self.is_closing()
      && self.pending_pick.is_none()
    {
      tracing::debug!("Overview lost the foreground; closing.");
      let was_done = self.is_done;
      self.close();
      if !was_done {
        self.send(OverviewAction::Deactivated);
      }
    }
  }

  fn cursor(&self) -> windows::core::PCWSTR {
    if self.interaction.drag.is_some() {
      IDC_SIZEALL
    } else if self.interaction.hover.is_some()
      || self.interaction.hover_control.is_some()
    {
      IDC_HAND
    } else {
      IDC_ARROW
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

    match msg {
      WM_OPEN_OVERVIEW => {
        // SAFETY: Posted by `NativeOverview::open` with an owned payload.
        let open = unsafe { Box::from_raw(wparam.0 as *mut Open) };
        self.open(open.session, open.frame, open.layout);
      }
      WM_UPDATE_OVERVIEW => {
        // SAFETY: Posted by `NativeOverview::update` with an owned frame.
        let frame =
          unsafe { Box::from_raw(wparam.0 as *mut OverviewFrame) };
        self.update(*frame);
      }
      WM_TOGGLE_OVERVIEW if is_open => self.on_toggle(wparam.0),
      WM_OVERVIEW_INPUT => {
        // SAFETY: Posted by `NativeOverview::input` with an owned input.
        let input =
          unsafe { Box::from_raw(wparam.0 as *mut OverviewInput) };
        if is_open {
          self.on_input(&input);
        }
      }
      WM_HIDE_OVERVIEW => self.on_hide(),
      WM_ICON_READY => {
        // Posted with the window whose icon arrived.
        let window = wparam.0.cast_signed();
        for screen in &mut self.screens {
          screen.icon_ready(window);
        }
      }
      WM_ACTIVATE => {
        self.on_activate(wparam, lparam);
        // Gives the window keyboard focus on activation.
        return None;
      }
      // Releasing the Alt key of the binding that opened the overview
      // would otherwise enter menu mode, swallowing the next key
      // press.
      WM_SYSCOMMAND if (wparam.0 & 0xfff0) == SC_KEYMENU as usize => {}
      WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP if is_open => {
        return self.on_key_message(msg, wparam, lparam);
      }
      WM_CHAR if is_open => {
        let text = u32::try_from(wparam.0).ok().and_then(char::from_u32);
        if let Some(text) = text.filter(|c| !c.is_control() && *c != ' ') {
          self.on_key(Key::Text(text));
        }
      }
      WM_MOUSEMOVE if is_open => {
        // `MK_LBUTTON` in `wparam`.
        self.on_mouse_move(
          hwnd,
          mouse_position(lparam),
          wparam.0 & 1 != 0,
        );
      }
      WM_MOUSELEAVE => {
        if is_open {
          self.on_mouse_leave(hwnd);
        } else if let Some(index) = self.screen_of(hwnd) {
          self.screens[index].is_tracking_leave = false;
        }
      }
      WM_LBUTTONDOWN if is_open => {
        self.on_left_down(hwnd, mouse_position(lparam));
      }
      WM_LBUTTONUP if is_open => self.on_left_up(),
      WM_MBUTTONDOWN if is_open => {
        self.on_middle_down(hwnd, mouse_position(lparam));
      }
      WM_MOUSEWHEEL | WM_MOUSEHWHEEL if is_open => {
        // The high word of `wparam` is the signed wheel delta, its low
        // word the keys held, and `lparam` the cursor in screen
        // coordinates.
        #[allow(clippy::cast_possible_truncation)]
        let delta = ((wparam.0 >> 16) as u16).cast_signed();
        let is_shifted = wparam.0 & MK_SHIFT.0 as usize != 0;
        let position = mouse_position(lparam);

        // Sideways pans the stack's strip: right for a tilt right, and
        // for the wheel turned down while holding shift.
        match (msg == WM_MOUSEHWHEEL, is_shifted) {
          (true, _) => self.on_pan(position, f32::from(delta)),
          (false, true) => self.on_pan(position, -f32::from(delta)),
          (false, false) => self.on_wheel(position, f32::from(delta)),
        }
      }
      WM_SETCURSOR if u32::try_from(lparam.0 & 0xffff) == Ok(HTCLIENT) => {
        // SAFETY: The cursors are system cursors.
        unsafe {
          if let Ok(cursor) = LoadCursorW(None, self.cursor()) {
            SetCursor(cursor);
          }
        }
        return Some(LRESULT(1));
      }
      _ => return None,
    }

    Some(LRESULT(0))
  }
}

/// The modifier `key` is, if it is one.
fn to_modifier(key: VIRTUAL_KEY) -> Option<Modifier> {
  match key {
    VK_MENU | VK_LMENU | VK_RMENU => Some(Modifier::Alt),
    VK_CONTROL | VK_LCONTROL | VK_RCONTROL => Some(Modifier::Ctrl),
    VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Some(Modifier::Shift),
    VK_LWIN | VK_RWIN => Some(Modifier::Win),
    _ => None,
  }
}

/// Whether `modifier` is held down now, wherever the keyboard focus is.
fn is_held(modifier: Modifier) -> bool {
  let keys: &[VIRTUAL_KEY] = match modifier {
    Modifier::Alt => &[VK_MENU],
    Modifier::Ctrl => &[VK_CONTROL],
    Modifier::Shift => &[VK_SHIFT],
    Modifier::Win => &[VK_LWIN, VK_RWIN],
  };
  keys.iter().any(|key| {
    // SAFETY: No preconditions.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
  })
}

/// The modifier held now, `Alt` first, as the keybinding that opened the
/// overview would still hold it.
fn held_modifier() -> Option<Modifier> {
  [
    Modifier::Alt,
    Modifier::Ctrl,
    Modifier::Win,
    Modifier::Shift,
  ]
  .into_iter()
  .find(|modifier| is_held(*modifier))
}

/// Whether a `Shift` key is held, as of the message being handled.
fn is_shifted() -> bool {
  // SAFETY: No preconditions.
  unsafe { GetKeyState(i32::from(VK_SHIFT.0)) < 0 }
}

/// Whether a `Ctrl` key is held, as of the message being handled.
fn is_ctrl_held() -> bool {
  // SAFETY: No preconditions.
  unsafe { GetKeyState(i32::from(VK_CONTROL.0)) < 0 }
}

/// The overview's key for a key press that types nothing, if it acts on
/// it. Typed characters arrive as `WM_CHAR` instead.
fn to_key(
  key: VIRTUAL_KEY,
  is_shifted: bool,
  is_ctrl: bool,
) -> Option<Key> {
  match key {
    VK_BACK if is_ctrl => Some(Key::CtrlBackspace),
    VK_LEFT if is_shifted => Some(Key::ShiftLeft),
    VK_RIGHT if is_shifted => Some(Key::ShiftRight),
    VK_LEFT => Some(Key::Left),
    VK_RIGHT => Some(Key::Right),
    VK_UP => Some(Key::Up),
    VK_DOWN => Some(Key::Down),
    VK_HOME => Some(Key::Home),
    VK_END => Some(Key::End),
    VK_RETURN => Some(Key::Enter),
    VK_SPACE => Some(Key::Space),
    VK_BACK => Some(Key::Backspace),
    VK_DELETE => Some(Key::Delete),
    VK_TAB if is_shifted => Some(Key::BackTab),
    VK_TAB => Some(Key::Tab),
    VK_ESCAPE => Some(Key::Escape),
    VK_F1 => Some(Key::F1),
    VK_F2 => Some(Key::F2),
    _ => None,
  }
}

/// The overview's key for a key pressed with `Alt` held, if it acts on
/// it: a letter, digit or `-` as a chord, and any other key as without
/// `Alt`, e.g. the arrows.
fn to_alt_key(key: VIRTUAL_KEY, is_shifted: bool) -> Option<Key> {
  let is_letter = (VK_A.0..=VK_Z.0).contains(&key.0);
  let is_digit = (VK_0.0..=VK_9.0).contains(&key.0);

  // The virtual-key codes of letters and digits are their ASCII codes.
  let chord = match key {
    VK_OEM_MINUS => Some('-'),
    _ if is_letter || is_digit => u8::try_from(key.0)
      .ok()
      .map(|code| char::from(code).to_ascii_lowercase()),
    _ => None,
  };

  match chord {
    Some(chord) if is_shifted => Some(Key::AltShift(chord)),
    Some(chord) => Some(Key::Alt(chord)),
    None => to_key(key, is_shifted, false),
  }
}

/// Milliseconds since `started`.
fn elapsed_ms(started: Instant) -> f32 {
  started.elapsed().as_secs_f32() * 1000.0
}

/// A duration of the style, as springs and marks take it.
#[allow(clippy::cast_precision_loss)]
fn to_ms(duration_ms: u32) -> f32 {
  duration_ms as f32
}

#[allow(clippy::cast_precision_loss)]
fn to_f32_size((width, height): (i32, i32)) -> (f32, f32) {
  (width as f32, height as f32)
}

/// Cursor position in screen coordinates.
fn cursor_position() -> (i32, i32) {
  let mut point = POINT::default();

  // SAFETY: `point` outlives the call.
  unsafe {
    let _ = GetCursorPos(&raw mut point);
  }

  (point.x, point.y)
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
      // Dropped while no longer borrowed: the screens' windows, pictures
      // and thumbnails go with it.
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

#[cfg(test)]
mod tests {
  use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_1, VK_BACK, VK_DELETE, VK_F4, VK_H, VK_LEFT, VK_MENU, VK_OEM_MINUS,
    VK_TAB,
  };

  use super::{is_strip_scrolled, restyle_windows, to_alt_key, to_key};
  use crate::{
    overview::state::Key, OverviewOnScreen, OverviewOverlay,
    OverviewOverlayKind, OverviewScreen, OverviewWindow,
    OverviewWorkspace, Rect,
  };

  #[test]
  fn keys_that_type_are_left_to_their_characters() {
    assert_eq!(to_key(VK_H, false, false), None);
    assert_eq!(to_key(VK_1, false, false), None);
    assert_eq!(to_key(VK_OEM_MINUS, false, false), None);

    assert_eq!(to_key(VK_DELETE, false, false), Some(Key::Delete));
    assert_eq!(to_key(VK_TAB, false, false), Some(Key::Tab));
    assert_eq!(to_key(VK_TAB, true, false), Some(Key::BackTab));

    assert_eq!(to_key(VK_BACK, false, false), Some(Key::Backspace));
    assert_eq!(to_key(VK_BACK, false, true), Some(Key::CtrlBackspace));
  }

  #[test]
  fn alt_makes_chords_of_letters_digits_and_minus() {
    assert_eq!(to_alt_key(VK_H, false), Some(Key::Alt('h')));
    assert_eq!(to_alt_key(VK_1, true), Some(Key::AltShift('1')));
    assert_eq!(to_alt_key(VK_OEM_MINUS, false), Some(Key::Alt('-')));

    // Other keys do as without it, and the rest are the system's.
    assert_eq!(to_alt_key(VK_LEFT, false), Some(Key::Left));
    assert_eq!(to_alt_key(VK_F4, false), None);
    assert_eq!(to_alt_key(VK_MENU, false), None);
  }

  fn workspace(name: &str, content_rect: Rect) -> OverviewWorkspace {
    OverviewWorkspace {
      name: name.to_string(),
      label: name.to_string(),
      content_rect,
      ..OverviewWorkspace::default()
    }
  }

  fn screen(
    id: u128,
    workspaces: Vec<OverviewWorkspace>,
  ) -> OverviewScreen {
    OverviewScreen {
      id,
      workspaces,
      ..OverviewScreen::default()
    }
  }

  #[test]
  fn only_a_moved_strip_counts_as_scrolled() {
    let area = Rect::from_xy(0, 0, 1920, 1040);
    let strip = |x| Rect::from_xy(x, 0, 3840, 1040);
    let old = [screen(
      1,
      vec![workspace("1", area.clone()), workspace("2", strip(0))],
    )];

    let scrolled = [screen(
      1,
      vec![workspace("1", area.clone()), workspace("2", strip(-960))],
    )];
    assert!(is_strip_scrolled(&old, &scrolled));

    let added = [screen(
      1,
      vec![
        workspace("1", area.clone()),
        workspace("2", strip(0)),
        workspace("3", area.clone()),
      ],
    )];
    assert!(!is_strip_scrolled(&old, &added));

    // The special workspace's card shows on each screen, offset to it.
    let elsewhere =
      [old[0].clone(), screen(2, vec![workspace("2", strip(1920))])];
    assert!(!is_strip_scrolled(&old, &elsewhere));
  }

  fn window(hwnd: isize, x: i32, border: Option<isize>) -> OverviewWindow {
    OverviewWindow {
      hwnd,
      title: String::new(),
      process_name: String::new(),
      rect: Rect::from_xy(x, 0, 960, 1040),
      is_tiling: true,
      is_minimized: false,
      is_hidden_tab: false,
      on_screen: OverviewOnScreen::Whole,
      opacity: if border.is_some() { 255 } else { 200 },
      overlays: border
        .map(|hwnd| OverviewOverlay {
          hwnd,
          kind: OverviewOverlayKind::Border,
          outset: [2; 4],
          is_shown: true,
        })
        .into_iter()
        .collect(),
      border: None,
    }
  }

  #[test]
  fn restyling_takes_the_new_looks_and_keeps_the_layout() {
    let area = Rect::from_xy(0, 0, 1920, 1040);
    let with = |windows| OverviewWorkspace {
      windows,
      ..workspace("1", area.clone())
    };
    let mut shown = [screen(
      1,
      vec![with(vec![window(1, 0, Some(11)), window(2, 960, None)])],
    )];

    // Focus moved from window 1 to window 2, which the WM also moved, and
    // a window came.
    let picked = [screen(
      1,
      vec![with(vec![
        window(1, 0, None),
        window(2, 480, Some(12)),
        window(3, 1440, None),
      ])],
    )];
    restyle_windows(&mut shown, &picked);

    let windows = &shown[0].workspaces[0].windows;
    assert_eq!(windows.len(), 2, "no window comes mid-zoom");
    assert_eq!(windows[0], window(1, 0, None));
    assert_eq!(windows[1], window(2, 960, Some(12)), "laid out as before");
  }
}
