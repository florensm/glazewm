//! One monitor's screen: a full-screen, topmost window, its wallpaper
//! dimmed behind a card per workspace.

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
  sync::OnceLock,
  time::{Duration, Instant},
};

use windows::{
  core::{w, ComInterface},
  Foundation::Numerics::{Vector2, Vector3},
  Win32::{
    Foundation::HWND,
    System::WinRT::Composition::ICompositorDesktopInterop,
    UI::WindowsAndMessaging::{
      DestroyWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST,
      HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
      WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
      WS_EX_TOPMOST,
    },
  },
  UI::Composition::{
    CompositionBrush, CompositionSurfaceBrush, ContainerVisual,
    Desktop::DesktopWindowTarget, SpriteVisual, Visual,
  },
};

use super::{
  badge::BadgeLook,
  captures::{Feed, Feeds},
  card::{Card, CardLook},
  input,
  input::Direction,
  layout::{self, Area, Arranged, CardState, Pose, Room},
  look::OverviewBackdrop,
  motion::{size, CardTarget, Motion, Timing, Track},
  panel::{Panel, PanelLook},
  screen_proc,
  search::Found,
  search_box::{SearchBox, SearchLook},
  settings_panel::SettingsPanel,
  shadow::ShadowLook,
  style::{
    OverviewCardWindows, OverviewCards, OverviewExposeCards,
    OverviewExposeSearch, OverviewMinimizedWindows, OverviewPose,
    OverviewSearch, OverviewSearchPosition, OverviewTransition,
  },
  window_visual::{ExposeLook, MinimizedLook, WindowLook},
};
use crate::{
  overview::settings::{SettingsFocus, SettingsPart},
  platform_impl::{
    composition::{
      overview_wallpaper_knobs, to_ui_color, with_composition_thread,
    },
    wallpaper_surface,
  },
  text::Fonts,
  window_class, Color, OverviewFrame, OverviewScreen, OverviewStyle, Rect,
};

/// Window class of every screen's window.
const CLASS_NAME: windows::core::PCWSTR = w!("WindowManager_Overview");

/// Laid over the wallpaper, `dim` opaque.
const SHADE: Color = Color {
  r: 0,
  g: 0,
  b: 0,
  a: 255,
};

/// How large the cards not zoomed into are at the real desktop, as they
/// fade.
const AWAY_SCALE: f32 = 0.92;

/// How far below their place cards rise from, as a part of the screen's
/// height.
const RISE: f32 = 0.08;

/// Where a card resting at `pose` is at the real desktop, faded out, as
/// `transition` brings it in and takes it away.
fn away(pose: Pose, transition: OverviewTransition, room: &Room) -> Pose {
  let faded = Pose {
    opacity: 0.0,
    ..pose
  };
  match transition {
    OverviewTransition::Rise => Pose {
      y: pose.y + RISE * room.size.1,
      ..faded
    },
    _ => Pose {
      scale: pose.scale * AWAY_SCALE,
      ..faded
    },
  }
}

/// Opacity below which a card is out of sight.
const UNSEEN: f32 = 0.01;

/// Sizes a visual to its parent.
const FILL_PARENT: Vector2 = Vector2 { X: 1.0, Y: 1.0 };

/// Where a screen's visuals go: the real desktop, which the overview
/// zooms out of on open and back into on close, or the overview itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
  Real,
  Open,
}

pub(super) struct Screen {
  /// Declared before `window`, so they go before the window they are on.
  cards: Vec<Card>,
  search: SearchBox,
  settings: SettingsPanel,
  panel: Panel,
  visuals: Visuals,

  window: ScreenWindow,

  /// Bounds of the monitor it covers, in physical pixels.
  bounds: Rect,

  /// Where its cards go, as of the last frame shown.
  arranged: Arranged,

  /// The selected card, which `states.selected` moves.
  selected: Option<usize>,

  /// The card last selected, whose windows stay spread as the selection
  /// goes to another screen, or the overview closes.
  last_selected: Option<usize>,

  /// The card under the cursor, which `states.hovered` moves.
  hovered: Option<usize>,

  /// Each card's workspace's name, and whether it has no windows, as of
  /// the last frame shown, for the states that move them.
  workspaces: Vec<(String, bool)>,

  /// Whether each card holds a search's hit, while searching, which
  /// `states.hit` and `states.miss` move.
  hits: Vec<bool>,

  /// Whether a search gathers its hits, as `search.gather` has it.
  gathers: bool,

  /// The cards with hits, in order, and where they go gathered, while a
  /// search gathers them.
  gathered: Option<(Vec<usize>, Arranged)>,

  /// How cards are laid out, as of the last frame shown.
  arrangement: OverviewCards,

  /// The card in front, in layouts with one: the selected one's, else
  /// the displayed workspace's.
  front: Option<usize>,

  /// How its cards look, as of the last frame shown.
  look: Option<CardLook>,

  /// The card of the workspace displayed on the monitor.
  displayed: Option<usize>,

  /// The shade's opacity in the overview.
  dim: f32,

  /// Of the monitor, as of the last frame shown.
  scale_factor: f32,

  /// Whether it shows a dock, as of the last frame shown.
  is_dock: bool,

  /// Whether `backdrop` shows other than the wallpaper behind the cards,
  /// as of the last frame shown.
  has_backdrop: bool,

  /// How its panel looks, as of the last frame shown; `None` for none.
  panel_look: Option<PanelLook>,

  /// Each card's workspace's label, and each window's title, as of the
  /// last frame shown, for the panel's header.
  labels: Vec<String>,
  titles: HashMap<isize, String>,

  /// The marked window, whose title the panel's header shows.
  marked_window: Option<isize>,
}

impl Screen {
  /// A hidden screen, with its visual tree set up.
  pub(super) fn new() -> crate::Result<Self> {
    let window = ScreenWindow::create()?;
    let visuals = Visuals::create(window.0)?;
    let search = SearchBox::create(&visuals.chrome)?;
    let settings = SettingsPanel::create(&visuals.chrome)?;
    let panel = Panel::create(&visuals.panel)?;

    Ok(Self {
      cards: Vec::new(),
      search,
      settings,
      panel,
      visuals,
      window,
      bounds: Rect::from_xy(0, 0, 0, 0),
      arranged: Arranged {
        poses: Vec::new(),
        columns: 1,
      },
      selected: None,
      last_selected: None,
      hits: Vec::new(),
      hovered: None,
      workspaces: Vec::new(),
      gathers: false,
      gathered: None,
      arrangement: OverviewCards::default(),
      front: None,
      look: None,
      displayed: None,
      dim: 0.0,
      scale_factor: 1.0,
      is_dock: false,
      has_backdrop: false,
      panel_look: None,
      labels: Vec::new(),
      titles: HashMap::new(),
      marked_window: None,
    })
  }

  pub(super) fn hwnd(&self) -> HWND {
    self.window.0
  }

  /// Shows `screen`'s workspaces as `frame`'s style has them, a card
  /// each, and covers its bounds, as a dock if the frame is one's, moving
  /// there at once if `is_shown`. Cards it
  /// adds are put at `stage`, faded out; at `Stage::Real`, the displayed
  /// card's windows show by DWM thumbnails until their captures' first
  /// frames.
  pub(super) fn show(
    &mut self,
    screen: &OverviewScreen,
    frame: &OverviewFrame,
    feeds: &mut Feeds,
    fonts: &mut Fonts,
    is_shown: bool,
    stage: Stage,
  ) -> crate::Result<()> {
    let (style, is_dock) = (&frame.style, frame.is_dock);
    if self.bounds != screen.bounds || self.is_dock != is_dock {
      self.bounds = screen.bounds.clone();
      self.is_dock = is_dock;
      if is_shown {
        self.raise();
      }
    }

    self.has_backdrop = style.backdrop.is_set();
    if self.visuals.wallpaper_for(
      &screen.bounds,
      &screen.rect,
      &style.backdrop,
    )? {
      // Its cards show the wallpaper they were made with.
      self.cards.clear();
    }
    self.dim = style.cards.clamped_dim();
    self.scale_factor = screen.scale_factor.max(0.5);

    let workspaces = screen
      .workspaces
      .iter()
      .filter(|workspace| !workspace.is_new && !workspace.is_special)
      .count();
    self.arrangement = style.cards.for_screen(screen.number, workspaces);
    self.panel_look =
      PanelLook::new(&style.panel, style.text, self.scale_factor);
    let top = self.panel_look.map_or(0.0, |panel| panel.header_room());
    let look =
      card_look(screen, style, &self.arrangement, self.window.0, top);
    self.displayed = screen
      .workspaces
      .iter()
      .position(|workspace| workspace.is_displayed);
    self.workspaces = screen
      .workspaces
      .iter()
      .map(|workspace| {
        (workspace.name.clone(), workspace.windows.is_empty())
      })
      .collect();
    self.labels = screen
      .workspaces
      .iter()
      .map(|workspace| workspace.label.clone())
      .collect();
    self.titles = screen
      .workspaces
      .iter()
      .flat_map(|workspace| &workspace.windows)
      .map(|window| (window.hwnd, window.title.clone()))
      .collect();
    let count = screen.workspaces.len();
    self.front = self.front.filter(|front| *front < count);
    self.last_selected =
      self.last_selected.filter(|selected| *selected < count);
    self.arrange(&look.room, count);
    let thumbnails = (stage == Stage::Real)
      .then_some(self.displayed)
      .flatten()
      .map(|index| (index, self.window.0));
    let added =
      self.sync_cards(screen, &look, feeds, fonts, thumbnails)?;
    self.look = Some(look);
    self.restack()?;

    for index in added {
      let Some(mut target) = self.target(index, stage, false) else {
        continue;
      };
      target.pose.opacity = 0.0;
      let card = &mut self.cards[index];
      let mut appear = Motion::default();
      appear.card(card.handles()?, None, target, Duration::ZERO);
      appear.jump()?;
      card.track = Track::at_rest(target.pose);
    }
    self.place_panel()?;
    self.show_header(fonts)
  }

  /// Puts the panel round the cards where they rest, or hides it.
  fn place_panel(&mut self) -> crate::Result<()> {
    let placed =
      self
        .panel_look
        .zip(self.look.as_ref())
        .and_then(|(panel, look)| {
          // Where the cards stay whatever the cursor, keys and search do.
          let poses = (0..self.arranged.poses.len())
            .filter_map(|index| {
              let pose = self.arranged.poses.get(index).copied()?;
              Some(self.with_states(pose, index, false, false))
            })
            .collect::<Vec<_>>();
          layout::panel_area(
            &poses,
            &look.room,
            panel.padding,
            panel.header_room(),
          )
          .map(|area| (area, panel))
        });
    self.panel.place(placed)
  }

  /// Shows what is marked in the panel's header: the marked window's
  /// title on the selected card, else that card's label.
  pub(super) fn show_header(
    &mut self,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let text = self.selected.map_or("", |selected| {
      self
        .marked_window
        .and_then(|hwnd| self.titles.get(&hwnd))
        .or_else(|| self.labels.get(selected))
        .map_or("", String::as_str)
    });
    let text = text.to_string();
    self.panel.set_header(&text, fonts)
  }

  /// Moves everything from `from`, or from where it is, to `to` along
  /// `timing`, cards opening or closing one after another as `open` and
  /// `close` have them. Returns how long it all takes.
  pub(super) fn go(
    &mut self,
    from: Option<Stage>,
    to: Stage,
    timing: Timing,
  ) -> crate::Result<Duration> {
    let now = Instant::now();
    let closing = to == Stage::Real;
    let delays = self.delays(from, to, timing);
    for index in 0..self.cards.len() {
      let Some(target) = self.target(index, to, closing) else {
        continue;
      };
      let start = from
        .and_then(|from| self.target(index, from, false))
        .map_or_else(
          || self.cards[index].track.pose(now),
          |start| start.pose,
        );
      let delay = delays.get(index).copied().unwrap_or_default();
      let card = &mut self.cards[index];
      card.track = Track::new(start, target.pose, timing, delay);
      // Drawn while seen at either end; `settle` trims it once over.
      card.set_shown(
        start.opacity > UNSEEN || target.pose.opacity > UNSEEN,
      )?;
    }
    self.motion(from, to, &delays)?.run(timing)?;
    let longest = delays.iter().max().copied().unwrap_or_default();
    Ok(timing.duration + longest)
  }

  /// How long after the first each card starts opening, for a motion
  /// from `from` to `to`, or closing; none start late otherwise.
  fn delays(
    &self,
    from: Option<Stage>,
    to: Stage,
    timing: Timing,
  ) -> Vec<Duration> {
    let count = self.cards.len();
    let none = vec![Duration::ZERO; count];
    let (closing, opening) = (
      to == Stage::Real,
      from == Some(Stage::Real) && to == Stage::Open,
    );
    let Some(look) = self.look.as_ref() else {
      return none;
    };
    if !(closing || opening) || timing.duration.is_zero() {
      return none;
    }
    let (order, stagger_ms) = if closing {
      (
        self.arrangement.close.order,
        self.arrangement.close.stagger_ms,
      )
    } else {
      (
        self.arrangement.open.order,
        self.arrangement.open.stagger_ms,
      )
    };
    if stagger_ms == 0 {
      return none;
    }

    let room = &look.room;
    let center = |pose: &Pose| {
      layout::corners(pose, room).map_or((pose.x, pose.y), |corners| {
        let (x, y) = corners
          .iter()
          .fold((0.0, 0.0), |(x, y), corner| (x + corner.0, y + corner.1));
        (x / 4.0, y / 4.0)
      })
    };
    // The card zoomed into or out of moves at once.
    let zoomed = (self.arrangement.transition == OverviewTransition::Zoom)
      .then_some(self.displayed)
      .flatten();
    let centers = (0..count)
      .map(|index| {
        let pose = self.pose(index)?;
        (Some(index) != zoomed && pose.opacity > UNSEEN)
          .then(|| center(&pose))
      })
      .collect::<Vec<_>>();
    let selected = if closing {
      self.displayed
    } else {
      self.front.or(self.displayed)
    };
    let selected = selected
      .and_then(|index| self.pose(index))
      .map_or((room.size.0 / 2.0, room.size.1 / 2.0), |pose| {
        center(&pose)
      });

    let ranks = layout::stagger_ranks(order, &centers, selected);
    let steps = ranks.iter().max().copied().unwrap_or(0);
    let step_ms = if closing {
      self.arrangement.close.step_ms(steps)
    } else {
      self.arrangement.open.step_ms(steps)
    };
    ranks
      .into_iter()
      .map(|rank| {
        let rank = u32::try_from(rank).unwrap_or(u32::MAX);
        Duration::from_millis(u64::from(rank.saturating_mul(step_ms)))
      })
      .collect()
  }

  /// Once its motions end, leaves the cards out of sight out of drawing.
  pub(super) fn settle(&self) -> crate::Result<()> {
    self.cards.iter().try_for_each(|card| {
      card.set_shown(card.track.end().opacity > UNSEEN)
    })
  }

  /// Brings card `index` to the front, if the layout follows the
  /// selection, moving the rest along `timing`, or at its next motion for
  /// `None`.
  pub(super) fn face(
    &mut self,
    index: usize,
    timing: Option<Timing>,
  ) -> crate::Result<()> {
    if !self.arrangement.layout.follow_selection
      || self.front == Some(index)
    {
      return Ok(());
    }
    let Some(room) = self.look.as_ref().map(|look| look.room) else {
      return Ok(());
    };
    self.front = Some(index);
    self.arrange(&room, self.cards.len());
    self.restack()?;
    self.place_panel()?;
    match timing {
      Some(timing) => self.go(None, Stage::Open, timing).map(|_| ()),
      None => Ok(()),
    }
  }

  /// Lays its `count` cards out on `room`, around the card in front.
  fn arrange(&mut self, room: &Room, count: usize) {
    let front = self.front.or(self.displayed).unwrap_or(0);
    let mut arranged =
      layout::arrange(&self.arrangement, room, count, front);
    // Each card turns the short way round the ring to its new place.
    if self.arrangement.layout.follow_selection {
      for (pose, before) in
        arranged.poses.iter_mut().zip(&self.arranged.poses)
      {
        pose.orbit +=
          360.0 * ((before.orbit - pose.orbit) / 360.0).round();
      }
    }
    self.arranged = arranged;
    self.regather(room);
  }

  /// Lays out the cards with hits on `room` as if alone, while a search
  /// gathers them, the selected one in front if the layout follows it.
  fn regather(&mut self, room: &Room) {
    self.gathered = None;
    if !self.gathers || self.hits.is_empty() {
      return;
    }
    let cards = self
      .hits
      .iter()
      .enumerate()
      .filter_map(|(index, is_hit)| is_hit.then_some(index))
      .collect::<Vec<_>>();
    let front = self
      .front
      .or(self.displayed)
      .and_then(|front| cards.iter().position(|&card| card == front))
      .unwrap_or(0);
    let arranged =
      layout::arrange(&self.arrangement, room, cards.len(), front);
    self.gathered = Some((cards, arranged));
  }

  /// The cards the keys step through, in order, while a search gathers
  /// its hits; `None` for all.
  pub(super) fn gathered_cards(&self) -> Option<&[usize]> {
    self.gathered.as_ref().map(|(cards, _)| cards.as_slice())
  }

  /// Draws its cards back to front.
  fn restack(&self) -> crate::Result<()> {
    let Some(room) = self.look.as_ref().map(|look| look.room) else {
      return Ok(());
    };
    self
      .stacking(&room)
      .into_iter()
      .filter_map(|index| self.cards.get(index))
      .try_for_each(Card::raise)
  }

  /// The order its cards are drawn in, back first.
  fn stacking(&self, room: &Room) -> Vec<usize> {
    let front = self.front.or(self.displayed).unwrap_or(0);
    let mut order = layout::stacking(room, &self.poses(), front);
    // A selected card a state moves goes over its neighbours.
    if let (true, Some(selected)) =
      (self.arrangement.states.moves(), self.selected)
    {
      if let Some(at) = order.iter().position(|&index| index == selected) {
        order.remove(at);
        order.push(selected);
      }
    }
    order
  }

  /// The card in front, if the layout brings the selected one there.
  pub(super) fn front(&self) -> Option<usize> {
    self
      .arrangement
      .layout
      .follow_selection
      .then(|| self.front.or(self.displayed))
      .flatten()
  }

  /// Moves the DWM thumbnails standing in for captures to where their
  /// cards are `at`. Returns whether any is left.
  pub(super) fn place_thumbnails(&mut self, at: Instant) -> bool {
    let Some(room) = self.look.as_ref().map(|look| look.room) else {
      return false;
    };
    let mut is_left = false;
    for card in &mut self.cards {
      is_left |= card.place_thumbnails(at, &room);
    }
    is_left
  }

  /// Everything of it going from `from`, if given, to `to`.
  fn motion(
    &self,
    from: Option<Stage>,
    to: Stage,
    delays: &[Duration],
  ) -> crate::Result<Motion> {
    // The card zoomed into or out of goes over those fading.
    if self.arrangement.transition == OverviewTransition::Zoom
      && (to == Stage::Real || from == Some(Stage::Real))
    {
      if let Some(card) = self.displayed.and_then(|i| self.cards.get(i)) {
        card.raise()?;
      }
    }

    let mut motion = Motion::default();
    for (index, card) in self.cards.iter().enumerate() {
      let Some(target) = self.target(index, to, to == Stage::Real) else {
        continue;
      };
      let start = from.and_then(|from| self.target(index, from, false));
      let delay = delays.get(index).copied().unwrap_or_default();
      motion.card(card.handles()?, start, target, delay);
    }

    // Zooming, the working area's wallpaper stays opaque, so the real
    // windows the WM shows under it stay hidden until the card lands on
    // them and the screen hides; the taskbar's part still fades.
    let work_at_real =
      if self.arrangement.transition == OverviewTransition::Zoom {
        1.0
      } else {
        0.0
      };
    // A backdrop other than the wallpaper shows in place of the working
    // area's too.
    let work_at_open = if self.has_backdrop { 0.0 } else { 1.0 };
    let backdrop = |stage: Stage| match stage {
      Stage::Real => [0.0, work_at_real, 0.0, 0.0],
      Stage::Open => [1.0, work_at_open, self.dim, 1.0],
    };
    let start = from.map(backdrop);
    let layers: [Visual; 4] = [
      self.visuals.wallpaper.cast()?,
      self.visuals.work_wallpaper.cast()?,
      self.visuals.shade.cast()?,
      self.panel.layer().cast()?,
    ];
    for (index, (layer, opacity)) in
      layers.into_iter().zip(backdrop(to)).enumerate()
    {
      motion.fade(layer, start.map(|start| start[index]), opacity);
    }
    Ok(motion)
  }

  /// The card at `point`, in the screen's pixels, where the cards rest
  /// in the overview.
  pub(super) fn card_at(&self, point: (f32, f32)) -> Option<usize> {
    let room = self.look.as_ref()?.room;
    let poses = self.poses();
    let order = self.stacking(&room);
    let hit = input::card_at(&poses, &order, &room, point);
    // A selected card its state moved still holds the cursor where it
    // was, so hovering doesn't move it away and back.
    hit.or_else(|| {
      [self.selected, self.hovered]
        .into_iter()
        .flatten()
        .find(|&card| {
          self.settled_pose(card).is_some_and(|settled| {
            settled.opacity > UNSEEN
              && input::point_on_card(&settled, &room, point).is_some()
          })
        })
    })
  }

  /// The top-most window of card `index` at `point`, in the screen's
  /// pixels.
  pub(super) fn window_at(
    &self,
    index: usize,
    point: (f32, f32),
  ) -> Option<isize> {
    let room = self.look.as_ref()?.room;
    let pose = self.pose(index)?;
    let on_card = input::point_on_card(&pose, &room, point)?;
    self.cards.get(index)?.window_at(on_card)
  }

  /// Bounds of the monitor it covers, in physical pixels.
  pub(super) fn bounds(&self) -> &Rect {
    &self.bounds
  }

  /// The layer over its cards, for what is dragged across them.
  pub(super) fn chrome(&self) -> &ContainerVisual {
    &self.visuals.chrome
  }

  /// Window `hwnd` of card `index` where it rests in the overview, in the
  /// screen's pixels (x, y, width, height), and its capture.
  pub(super) fn window_on_screen(
    &self,
    index: usize,
    hwnd: isize,
  ) -> Option<(Area, Rc<Feed>)> {
    let room = self.look.as_ref()?.room;
    let pose = self.pose(index)?;
    let ((x, y, width, height), feed) =
      self.cards.get(index)?.window_on_card(hwnd)?;
    // Where it shows on a turned or bent card, as an upright rect.
    let corners = [
      (x, y),
      (x + width, y),
      (x + width, y + height),
      (x, y + height),
    ]
    .map(|point| layout::card_point(&pose, &room, point));
    let (mut left, mut top) = (f32::MAX, f32::MAX);
    let (mut right, mut bottom) = (f32::MIN, f32::MIN);
    for (px, py) in corners.into_iter().collect::<Option<Vec<_>>>()? {
      (left, top) = (left.min(px), top.min(py));
      (right, bottom) = (right.max(px), bottom.max(py));
    }
    Some(((left, top, right - left, bottom - top), feed))
  }

  /// Where `point`, in the screen's pixels, lands on card `index`'s
  /// workspace, in the screen coordinates its windows sit at.
  pub(super) fn workspace_point(
    &self,
    index: usize,
    point: (f32, f32),
  ) -> Option<crate::Point> {
    let room = self.look.as_ref()?.room;
    let pose = self.pose(index)?;
    let on_card = input::point_on_card(&pose, &room, point)?;
    Some(self.cards.get(index)?.workspace_point(on_card))
  }

  /// Shows window `hwnd` faint wherever it is while dragged, or whole
  /// again.
  pub(super) fn set_lifted(&self, hwnd: isize, is_lifted: bool) {
    for card in &self.cards {
      if let Err(err) = card.set_lifted(hwnd, is_lifted) {
        tracing::debug!("Failed to lift a window: {err}");
      }
    }
  }

  /// Cards per row, which the arrow keys move up and down by.
  pub(super) fn columns(&self) -> usize {
    self
      .gathered
      .as_ref()
      .map_or(self.arranged.columns, |(_, arranged)| arranged.columns)
  }

  /// Marks card `selected`, dimming the others, and window `window`,
  /// which takes a focused window's border; nothing for `None`.
  ///
  /// Returns whether a state moves a card, for `restate` to show.
  pub(super) fn mark(
    &mut self,
    selected: Option<usize>,
    window: Option<isize>,
  ) -> crate::Result<bool> {
    let dim = self.arrangement.clamped_selection_dim();
    self.last_selected = selected.or(self.last_selected);
    let exposed = self.exposed();
    for (index, card) in self.cards.iter_mut().enumerate() {
      let is_shaded = selected.is_some_and(|selected| selected != index);
      let is_outlined = selected == Some(index);
      card.mark(if is_shaded { dim } else { 0.0 }, is_outlined, window)?;
      card.set_exposed(exposed.is_none_or(|exposed| exposed == index))?;
    }
    let is_changed = self.selected != selected;
    self.selected = selected;
    self.marked_window = window;
    Ok(is_changed && self.arrangement.states.moves())
  }

  /// The one card whose windows spread, or `None` for all.
  fn exposed(&self) -> Option<usize> {
    let cards = self.arrangement.windows.expose.cards;
    (cards == OverviewExposeCards::Selected)
      .then(|| self.last_selected.or(self.displayed).unwrap_or(0))
  }

  /// The window of card `index` the arrow key `direction` goes to from
  /// window `from`, or coming onto the card, as `Card::window_beside`.
  pub(super) fn window_beside(
    &self,
    index: usize,
    from: Option<isize>,
    direction: Direction,
  ) -> Option<isize> {
    self.cards.get(index)?.window_beside(from, direction)
  }

  /// Moves the cards along `timing` to where their states now put them.
  pub(super) fn restate(&mut self, timing: Timing) -> crate::Result<()> {
    if self.look.is_none() {
      return Ok(());
    }
    self.restack()?;
    self.go(None, Stage::Open, timing).map(|_| ())
  }

  /// Takes card `hovered` as the one under the cursor, or none.
  ///
  /// Returns whether a state moves a card, for `restate` to show.
  pub(super) fn set_hovered(&mut self, hovered: Option<usize>) -> bool {
    let is_changed = self.hovered != hovered;
    self.hovered = hovered;
    is_changed
      && self.arrangement.states.hovered != OverviewPose::default()
  }

  /// Leans card `hovered` toward `point` by up to `lean` degrees, and
  /// stands the rest straight.
  pub(super) fn lean(
    &self,
    hovered: Option<(usize, (f32, f32))>,
    lean: f32,
  ) -> crate::Result<()> {
    let Some(look) = &self.look else {
      return Ok(());
    };
    for (index, (card, pose)) in
      self.cards.iter().zip(&self.poses()).enumerate()
    {
      let (about_x, about_y) = match hovered {
        Some((hovered, point)) if hovered == index && lean > 0.0 => {
          input::lean_toward(pose, &look.room, point, lean)
        }
        _ => (0.0, 0.0),
      };
      card.lean_to(about_x, about_y)?;
    }
    Ok(())
  }

  /// Shows the windows `matches` lacks, and the cards with none of them,
  /// as `search` has them look, or brings every one back for `None`.
  /// The cards with hits gather if `search` has them, unless there are
  /// none on any screen: all would go.
  ///
  /// Returns whether a card moves, for `restate` to show.
  pub(super) fn set_misses(
    &mut self,
    matches: Option<&HashSet<isize>>,
    search: &OverviewSearch,
    fonts: &mut Fonts,
  ) -> crate::Result<bool> {
    let mut hits = Vec::with_capacity(self.cards.len());
    for card in &mut self.cards {
      let is_empty = card.set_misses(matches, search, fonts)?;
      if matches.is_some() {
        hits.push(!is_empty);
      }
    }
    let gathers =
      search.gather && matches.is_some_and(|hits| !hits.is_empty());
    let was_gathering = self.gathers;
    let is_changed = self.hits != hits || was_gathering != gathers;
    self.hits = hits;
    self.gathers = gathers;
    if is_changed {
      if let Some(room) = self.look.as_ref().map(|look| look.room) {
        self.regather(&room);
      }
    }
    Ok(
      is_changed
        && (self.arrangement.states.moves() || was_gathering || gathers),
    )
  }

  /// Card `index`'s pose in the overview, moved by every state it is in.
  /// A search gathering its hits puts them where it gathers them, and the
  /// rest out of sight.
  fn pose(&self, index: usize) -> Option<Pose> {
    self.stated_pose(index, true)
  }

  /// Card `index`'s pose moved by its states but hovered and selected:
  /// where it stays whatever the cursor and the keys do.
  fn settled_pose(&self, index: usize) -> Option<Pose> {
    self.stated_pose(index, false)
  }

  /// Card `index`'s pose moved by its states, hovered and selected only
  /// with `with_pointing`.
  fn stated_pose(
    &self,
    index: usize,
    with_pointing: bool,
  ) -> Option<Pose> {
    let pose = self.rest_pose(index)?;
    Some(self.with_states(pose, index, with_pointing, true))
  }

  /// `pose` of card `index` moved by its states, hovered and selected
  /// only with `with_pointing`, and a search's hit or miss only with
  /// `with_search`.
  fn with_states(
    &self,
    pose: Pose,
    index: usize,
    with_pointing: bool,
    with_search: bool,
  ) -> Pose {
    let Some(look) = &self.look else {
      return pose;
    };
    let (name, is_empty) = self
      .workspaces
      .get(index)
      .map_or(("", false), |(name, is_empty)| (name.as_str(), *is_empty));
    let card = CardState {
      name,
      is_displayed: self.displayed == Some(index),
      is_empty,
      hit: self.hits.get(index).copied().filter(|_| with_search),
      is_hovered: with_pointing && self.hovered == Some(index),
      is_selected: with_pointing && self.selected == Some(index),
    };
    layout::stated(pose, &self.arrangement.states, &card, &look.room)
  }

  /// Card `index`'s pose in the overview before its states: where a
  /// search gathering its hits puts it, out of sight if it isn't one, or
  /// where the layout does.
  fn rest_pose(&self, index: usize) -> Option<Pose> {
    let Some((cards, arranged)) = &self.gathered else {
      return self.arranged.poses.get(index).copied();
    };
    match cards.iter().position(|&card| card == index) {
      Some(at) => arranged.poses.get(at).copied(),
      None => self.arranged.poses.get(index).map(|pose| Pose {
        opacity: 0.0,
        ..*pose
      }),
    }
  }

  /// Every card's pose in the overview, as `pose` has it.
  fn poses(&self) -> Vec<Pose> {
    (0..self.arranged.poses.len())
      .filter_map(|index| self.pose(index))
      .collect()
  }

  /// Draws window `hwnd`'s badge again on its cards, for its icon that
  /// just arrived.
  pub(super) fn redraw_badge(&mut self, hwnd: isize, fonts: &mut Fonts) {
    for card in &mut self.cards {
      card.redraw_badge(hwnd, fonts);
    }
  }

  /// Shows `search`, a query and how many windows it matches, where the
  /// style puts it, or hides it for `None`.
  pub(super) fn show_search(
    &mut self,
    search: Option<(&str, Option<&Found>)>,
    style: &OverviewStyle,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    let Some(look) = &self.look else {
      return self.search.hide();
    };
    let how = &style.search;
    let text_size = how
      .clamped_text_size()
      .map_or(look.label_size, |size| size * self.scale_factor);
    let (height, margin) = (look.room.size.1, look.room.area[1]);
    let search_look = SearchLook {
      width: look.room.size.0,
      middle: match how.position {
        OverviewSearchPosition::Top => margin / 2.0,
        OverviewSearchPosition::Middle => height / 2.0,
        OverviewSearchPosition::Bottom => height - margin / 2.0,
      },
      text_size,
      corner_radius: how
        .clamped_corner_radius()
        .map(|radius| radius * self.scale_factor),
      fill: style.surface,
      text: style.text,
      subtext: style.subtext,
      no_match: how.no_match_color,
      shakes: how.shake,
    };
    self.search.show(search, &search_look, fonts)
  }

  /// Shows the settings panel as `focus` has it, or hides it for `None`.
  pub(super) fn show_settings(
    &mut self,
    focus: Option<&SettingsFocus>,
    style: &OverviewStyle,
  ) -> crate::Result<()> {
    #[allow(clippy::cast_precision_loss)]
    let size = (self.bounds.width() as f32, self.bounds.height() as f32);
    self.settings.show(focus, style, self.scale_factor, size)
  }

  /// The part of the settings panel at `point`, in the screen's pixels,
  /// if it shows there.
  pub(super) fn settings_at(
    &self,
    point: (f32, f32),
  ) -> Option<SettingsPart> {
    self.settings.hit(point)
  }

  /// Stands every card straight at once, e.g. before a zoom.
  pub(super) fn unlean(&self) -> crate::Result<()> {
    self.cards.iter().try_for_each(Card::unlean)
  }

  /// Where card `index` goes at `stage`; at `Stage::Real`, where it
  /// ends `closing`, else where it starts opening.
  fn target(
    &self,
    index: usize,
    stage: Stage,
    closing: bool,
  ) -> Option<CardTarget> {
    let look = self.look.as_ref()?;
    let pose = self.pose(index)?;
    let open = CardTarget {
      pose,
      radius: look.radius,
      label_gap: look.label_gap(),
      label_opacity: if self.arrangement.show_labels {
        1.0
      } else {
        0.0
      },
    };
    let transition = self.arrangement.transition;

    Some(match stage {
      Stage::Open => open,
      // A dock's strip is beside the desktop, not over it.
      Stage::Real
        if transition == OverviewTransition::Zoom
          && self.displayed == Some(index)
          && !self.is_dock =>
      {
        CardTarget {
          pose: Pose::real(self.real_center(look)),
          radius: 0.0,
          label_opacity: 0.0,
          ..open
        }
      }
      Stage::Real => CardTarget {
        pose: self.away(pose, closing, &look.room),
        label_opacity: 0.0,
        ..open
      },
    })
  }

  /// Where a card resting at `pose` is at the real desktop: where
  /// `close.to` or `open.from` puts it, if set, else where `transition`
  /// does.
  fn away(&self, pose: Pose, closing: bool, room: &Room) -> Pose {
    let custom = if closing {
      &self.arrangement.close.to
    } else {
      &self.arrangement.open.from
    };
    if *custom == OverviewPose::default() {
      away(pose, self.arrangement.transition, room)
    } else {
      layout::shifted(pose, custom, room)
    }
  }

  /// The middle of the working area, from the screen's top-left.
  #[allow(clippy::cast_precision_loss)]
  fn real_center(&self, look: &CardLook) -> (f32, f32) {
    let work = &look.work;
    (
      (work.x() - self.bounds.x()) as f32 + look.room.card.0 / 2.0,
      (work.y() - self.bounds.y()) as f32 + look.room.card.1 / 2.0,
    )
  }

  /// Keeps a card per workspace of `screen`, in its order, reusing those
  /// of workspaces it showed already. Returns the indices of those it
  /// added.
  fn sync_cards(
    &mut self,
    screen: &OverviewScreen,
    look: &CardLook,
    feeds: &mut Feeds,
    fonts: &mut Fonts,
    thumbnails: Option<(usize, HWND)>,
  ) -> crate::Result<Vec<usize>> {
    let mut old = std::mem::take(&mut self.cards);
    let mut added = Vec::new();
    for workspace in &screen.workspaces {
      let reused = old
        .iter()
        .position(|card| card.name() == workspace.name)
        .map(|index| old.swap_remove(index));
      let card = if let Some(card) = reused {
        card
      } else {
        added.push(self.cards.len());
        Card::create(
          &self.visuals.cards,
          &self.visuals.labels,
          &self.visuals.card_wallpaper,
        )?
      };
      self.cards.push(card);
    }
    drop(old);

    let exposed = self.exposed();
    for (index, (card, workspace)) in
      self.cards.iter_mut().zip(&screen.workspaces).enumerate()
    {
      let thumbnail_on = thumbnails
        .filter(|(displayed, _)| *displayed == index)
        .map(|(_, hwnd)| hwnd);
      card.show(
        workspace,
        look,
        (
          self.arrangement.bends(),
          exposed.is_none_or(|exposed| exposed == index),
        ),
        feeds,
        fonts,
        thumbnail_on,
      )?;
    }
    Ok(added)
  }

  /// Shows it over every other window on its monitor, without taking
  /// the foreground. A dock goes over the other windows that aren't
  /// topmost instead, so a fullscreen window still covers it.
  pub(super) fn raise(&self) {
    let bounds = &self.bounds;
    let above = if self.is_dock {
      HWND_NOTOPMOST
    } else {
      HWND_TOPMOST
    };
    // SAFETY: `self.window` is the screen's window, on this thread.
    let result = unsafe {
      SetWindowPos(
        self.window.0,
        above,
        bounds.x(),
        bounds.y(),
        bounds.width(),
        bounds.height(),
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
      )
    };
    if let Err(err) = result {
      tracing::warn!("Failed to show an overview screen: {err}");
    }
  }

  /// Hides it, letting go of its cards and so of the captures only they
  /// showed.
  pub(super) fn hide(&mut self) {
    // SAFETY: `self.window` is the screen's window, on this thread.
    unsafe {
      ShowWindow(self.window.0, SW_HIDE);
    }
    self.cards.clear();
    if let Err(err) = self.search.hide() {
      tracing::debug!("Failed to hide the search box: {err}");
    }
    if let Err(err) = self.settings.hide() {
      tracing::debug!("Failed to hide the settings panel: {err}");
    }
    self.look = None;
    self.displayed = None;
    self.front = None;
    self.arranged.poses.clear();
    self.selected = None;
    self.last_selected = None;
    self.hits.clear();
    self.gathered = None;
    self.marked_window = None;
    if let Err(err) = self.panel.place(None) {
      tracing::debug!("Failed to hide the panel: {err}");
    }
  }

  /// Whether `hwnd` is its window.
  pub(super) fn is(&self, hwnd: HWND) -> bool {
    self.window.0 == hwnd
  }
}

/// How `screen`'s cards look in `style`.
#[allow(clippy::cast_precision_loss)]
fn card_look(
  screen: &OverviewScreen,
  style: &OverviewStyle,
  cards: &OverviewCards,
  window: HWND,
  top: f32,
) -> CardLook {
  let (bounds, work) = (&screen.bounds, &screen.rect);
  let scale_factor = screen.scale_factor.max(0.5);
  let room = Room::new(
    (bounds.width() as f32, bounds.height() as f32),
    (work.width().max(1) as f32, work.height().max(1) as f32),
    cards,
    scale_factor,
    top,
  );

  CardLook {
    room,
    work: work.clone(),
    radius: style.corner_radius * scale_factor,
    label_size: cards.clamped_label_size() * scale_factor,
    label_position: cards.label_position,
    text: style.label,
    outline: Some(style.outline.clamped_width())
      .filter(|width| *width > 0.0)
      .map(|width| {
        (
          width * scale_factor,
          style.outline.color.unwrap_or(style.accent),
        )
      }),
    shadow: ShadowLook::new(&style.shadow, scale_factor),
    windows: window_look(&cards.windows, style, scale_factor, window),
  }
}

/// How windows look on cards of `scale_factor`, told on `window` as their
/// icons arrive.
fn window_look(
  windows: &OverviewCardWindows,
  style: &OverviewStyle,
  scale_factor: f32,
  window: HWND,
) -> WindowLook {
  let badge = |icons, titles| BadgeLook {
    size: windows.clamped_badge_size() * scale_factor,
    icons,
    titles,
    position: windows.badge_position,
    fill: style.surface,
    text: style.text,
    notify: window.0,
  };
  WindowLook {
    gap: windows.clamped_gap() * scale_factor,
    corner_radius: windows
      .clamped_corner_radius()
      .map(|radius| radius * scale_factor),
    badge: windows
      .has_badge()
      .then(|| badge(windows.icons, windows.titles)),
    tile: (!windows.previews).then_some(style.surface),
    // A minimized window can't be captured, so its tile always tells
    // what it is.
    minimized: match windows.minimized {
      OverviewMinimizedWindows::Hidden => None,
      shown => Some(MinimizedLook {
        is_found_only: shown == OverviewMinimizedWindows::Search,
        tile: style.surface,
        badge: badge(true, true),
      }),
    },
    hit: Some(style.search.clamped_hit_outline())
      .filter(|width| *width > 0.0)
      .map(|width| {
        (
          width * scale_factor,
          style.search.hit_color.unwrap_or(style.accent),
        )
      }),
    expose: windows.expose.is_on().then(|| ExposeLook {
      style: windows.expose.style,
      gap: windows.expose.clamped_gap() * scale_factor,
      max_size: windows.expose.clamped_max_size(),
      small_window_boost: windows.expose.clamped_small_window_boost(),
      shows_tabs: windows.expose.shows_tabs(),
      lift: windows.expose.clamped_lift(),
      arrow_keys: windows.expose.arrow_keys,
      motion: windows.expose.motion,
      gathers: windows.expose.search == OverviewExposeSearch::Gather,
      miss_shrink: 1.0 - windows.expose.clamped_miss_scale(),
    }),
  }
}

/// The screen's visual tree: the wallpaper and its shade, then the cards,
/// then their names, then the search box.
struct Visuals {
  /// Binds the tree to the window. Kept alive but never touched again:
  /// dropping it would unbind composition from the window.
  _target: DesktopWindowTarget,
  wallpaper: SpriteVisual,

  /// The working area's part of the wallpaper, over `wallpaper`, kept
  /// opaque through a zoom.
  work_wallpaper: SpriteVisual,
  shade: SpriteVisual,

  /// Holds the panel under the cards.
  panel: ContainerVisual,
  cards: ContainerVisual,
  labels: ContainerVisual,
  chrome: ContainerVisual,

  /// The working area's part of the wallpaper, which each card shows.
  card_wallpaper: CompositionSurfaceBrush,

  /// The bounds and working area, the wallpaper's generation, and the
  /// backdrop, the wallpaper was set up for.
  wallpaper_of: Option<(Rect, Rect, u64, BackdropKey)>,
}

/// What of `OverviewBackdrop` the wallpaper was set up for: its blur's
/// bits and its color.
type BackdropKey = (u32, Option<Color>);

impl Visuals {
  /// Roots a tree on `hwnd`, which must have been created with
  /// `WS_EX_NOREDIRECTIONBITMAP`.
  fn create(hwnd: HWND) -> crate::Result<Self> {
    let hwnd = hwnd.0;

    with_composition_thread(move |compositor, _| {
      // SAFETY: `hwnd` is a valid, already-created top-level window.
      let target = unsafe {
        compositor
          .cast::<ICompositorDesktopInterop>()?
          .CreateDesktopWindowTarget(HWND(hwnd), true)?
      };

      let root = compositor.CreateContainerVisual()?;
      root.SetRelativeSizeAdjustment(FILL_PARENT)?;
      let wallpaper = compositor.CreateSpriteVisual()?;
      let work_wallpaper = compositor.CreateSpriteVisual()?;
      let shade = compositor.CreateSpriteVisual()?;
      shade.SetRelativeSizeAdjustment(FILL_PARENT)?;
      shade.SetBrush(
        &compositor.CreateColorBrushWithColor(to_ui_color(SHADE))?,
      )?;
      let panel = compositor.CreateContainerVisual()?;
      panel.SetRelativeSizeAdjustment(FILL_PARENT)?;
      let cards = compositor.CreateContainerVisual()?;
      cards.SetRelativeSizeAdjustment(FILL_PARENT)?;
      let labels = compositor.CreateContainerVisual()?;
      labels.SetRelativeSizeAdjustment(FILL_PARENT)?;
      let chrome = compositor.CreateContainerVisual()?;
      chrome.SetRelativeSizeAdjustment(FILL_PARENT)?;

      let children = root.Children()?;
      children.InsertAtTop(&wallpaper)?;
      children.InsertAtTop(&work_wallpaper)?;
      children.InsertAtTop(&shade)?;
      children.InsertAtTop(&panel)?;
      children.InsertAtTop(&cards)?;
      children.InsertAtTop(&labels)?;
      children.InsertAtTop(&chrome)?;
      target.SetRoot(&root)?;

      Ok(Self {
        _target: target,
        wallpaper,
        work_wallpaper,
        shade,
        panel,
        cards,
        labels,
        chrome,
        card_wallpaper: compositor.CreateSurfaceBrush()?,
        wallpaper_of: None,
      })
    })
  }

  /// Shows the wallpaper of the monitor with `bounds` and working area
  /// `work` behind the cards as `backdrop` has it, baking it anew only if
  /// any of them or the wallpaper changed. Returns whether it did, which
  /// gives the cards a new brush.
  #[allow(clippy::cast_precision_loss)]
  fn wallpaper_for(
    &mut self,
    bounds: &Rect,
    work: &Rect,
    backdrop: &OverviewBackdrop,
  ) -> crate::Result<bool> {
    wallpaper_surface::poll_for_changes();
    let blur = backdrop.clamped_blur();
    let wanted = (
      bounds.clone(),
      work.clone(),
      wallpaper_surface::generation(),
      (blur.to_bits(), backdrop.color),
    );
    if self.wallpaper_of.as_ref() == Some(&wanted) {
      return Ok(false);
    }

    let (bounds_now, work_now) = (bounds.clone(), work.clone());
    let color = backdrop.color;
    let (fill, monitor, crop) =
      with_composition_thread(move |compositor, _| {
        // The cards show the wallpaper sharp, whatever is behind them.
        let (sharp, blurred) = (
          overview_wallpaper_knobs(0.0),
          overview_wallpaper_knobs(blur),
        );
        let (fill, monitor) = wallpaper_surface::fill_brush(
          &compositor,
          &bounds_now,
          blurred,
          wallpaper_surface::FULL_SCALE,
        )?;
        let fill: CompositionBrush = match color {
          Some(color) => compositor
            .CreateColorBrushWithColor(to_ui_color(color))?
            .cast()?,
          None => fill.cast()?,
        };
        let (crop, _) = wallpaper_surface::crop_brush(
          &compositor,
          &work_now,
          sharp,
          1.0,
        )?;
        Ok((fill, monitor, crop))
      })?;

    self.wallpaper.SetBrush(&fill)?;
    self.wallpaper.SetOffset(Vector3 {
      X: (monitor.x() - bounds.x()) as f32,
      Y: (monitor.y() - bounds.y()) as f32,
      Z: 0.0,
    })?;
    self
      .wallpaper
      .SetSize(size(monitor.width() as f32, monitor.height() as f32))?;
    self.work_wallpaper.SetBrush(&crop)?;
    self.work_wallpaper.SetOffset(Vector3 {
      X: (work.x() - bounds.x()) as f32,
      Y: (work.y() - bounds.y()) as f32,
      Z: 0.0,
    })?;
    self
      .work_wallpaper
      .SetSize(size(work.width() as f32, work.height() as f32))?;
    self.card_wallpaper = crop;
    self.wallpaper_of = Some(wanted);
    Ok(true)
  }
}

/// A screen's window, destroyed on drop.
struct ScreenWindow(HWND);

impl ScreenWindow {
  /// A hidden, full-screen popup.
  ///
  /// `WS_EX_NOREDIRECTIONBITMAP`: only its visual tree draws it.
  /// `WS_EX_NOACTIVATE`: clicking a screen leaves the foreground, and so
  /// the keyboard, on the one the overview opened with; each still takes
  /// the foreground when asked to.
  fn create() -> crate::Result<Self> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    window_class::ensure_class_registered(
      &REGISTERED,
      CLASS_NAME,
      screen_proc,
    );

    window_class::create_popup(
      CLASS_NAME,
      WS_EX_TOPMOST
        | WS_EX_TOOLWINDOW
        | WS_EX_NOREDIRECTIONBITMAP
        | WS_EX_NOACTIVATE,
      &Rect::from_xy(0, 0, 0, 0),
      "overview screen",
    )
    .map(Self)
  }
}

impl Drop for ScreenWindow {
  fn drop(&mut self) {
    // SAFETY: Created in `ScreenWindow::create` on this thread, and
    // destroyed once.
    unsafe {
      let _ = DestroyWindow(self.0);
    }
  }
}
