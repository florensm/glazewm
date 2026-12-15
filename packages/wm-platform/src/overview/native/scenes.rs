//! The scenes of the activities: each workspace's windows laid out on
//! their own rather than on its card.

use std::cmp::Ordering;

use super::{cards::screen_rect, to_f32_size, to_ms, Screen, ScreenFrame};

/// Gap, in logical pixels, a sliding scene keeps from the one it slides
/// past.
const SLIDE_GAP: f32 = 48.0;

use crate::{
  overview::{
    chrome::note_size,
    expose::{arrange, shelf, Arrangement},
    layout::{self, CardView, RectF, Tile},
    native::cards::SEARCH_MISS_OPACITY,
    scene::{Scene, SceneWindow},
    state::ScreenFocus,
  },
  OverviewExposeMinimized, OverviewExposeSearch,
  OverviewExposeSearchScope, OverviewPace, OverviewRowSide,
  OverviewSpringPace, OverviewStripView, OverviewSwitchStyle,
  OverviewWorkspace,
};

/// Where a scene window shows now, before the camera, and how strongly.
///
/// `landing` is the openness while its workspace is zoomed into on close:
/// it then heads on from where it is, and as strongly as it shows, to
/// where and as strongly as it settles, getting there as the zoom ends
/// however far its own springs had to go, e.g. for a workspace picked
/// before it had slid in.
pub(super) fn scene_window_shown(
  window: &SceneWindow,
  landing: Option<f32>,
) -> (RectF, f32) {
  let (rect, alpha) = (window.rect(), window.alpha());

  // Landing, it settles where it heads, at its own size.
  let (rect, alpha, lift) = match landing {
    Some(openness) => {
      let closed = 1.0 - openness.clamp(0.0, 1.0);
      (
        rect.lerp(&window.target(), closed),
        alpha + (window.alpha_target() - alpha) * closed,
        window.lift() * (1.0 - closed),
      )
    }
    None => (rect, alpha, window.lift()),
  };
  let (grow_w, grow_h) = (rect.w * lift, rect.h * lift);
  (
    RectF::new(
      rect.x - grow_w / 2.0,
      rect.y - grow_h / 2.0,
      rect.w + grow_w,
      rect.h + grow_h,
    ),
    alpha,
  )
}

/// What of `workspace` a scene shows, in screen coordinates: its whole
/// strip, or what its monitor shows, as `strip` has it.
pub(super) fn scene_content(
  workspace: &OverviewWorkspace,
  frame: &ScreenFrame,
  strip: OverviewStripView,
) -> RectF {
  match strip {
    OverviewStripView::Visible => RectF::from_rect(&frame.rect),
    OverviewStripView::Whole => RectF::from_rect(&workspace.content_rect),
  }
}

/// How the layout places a scene's windows over `area`: spread as `how`
/// has them, or as laid out, the shelf along the bottom taking minimized
/// windows and a search's misses as it has them.
struct Placing {
  area: RectF,
  how: Arrangement,
  /// Whether the windows spread with no search spreading them.
  spreads: bool,
  /// The shelf windows go on, if any do.
  shelf: ShelfLook,
  /// Whether minimized windows go on the shelf.
  shelves_minimized: bool,
  search: OverviewExposeSearch,
  /// The screen's own rect, which a peeked window is enlarged within.
  view: RectF,
}

/// Sizes of a scene's shelf, in physical pixels.
#[derive(Clone, Copy)]
struct ShelfLook {
  height: f32,
  label: f32,
}

/// Height of the previews on a scene's shelf, in logical pixels.
const SHELF_HEIGHT: f32 = 96.0;

/// Labels over a scene's shelf: of minimized windows, and of a search's
/// misses.
pub(super) const SHELF_LABEL: &str = "Minimized";
const MISSES_LABEL: &str = "Not matching";

/// A preview's crop showing all of its window.
const WHOLE: RectF = RectF::new(0.0, 0.0, 1.0, 1.0);

/// Part of the screen's width and height a peeked window takes at most.
const PEEK_SHARE: (f32, f32) = (0.84, 0.8);

/// How strongly the other windows show while one is peeked at.
const PEEK_DIM: f32 = 0.22;

/// Where a window settles, and how strongly it shows there, as a part of
/// its usual strength.
type Settled = Option<(RectF, f32)>;

/// What placing a scene's windows needs of the search and the keyboard:
/// the matches, if a search has any, and the window peeked at.
struct Focused<'a> {
  matches: Option<&'a [isize]>,
  peeked: Option<isize>,
}

impl Focused<'_> {
  /// Whether a search is on that window `hwnd` doesn't match.
  fn misses(&self, hwnd: isize) -> bool {
    self.matches.is_some_and(|matches| !matches.contains(&hwnd))
  }
}

/// What placing a window goes by.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
  hwnd: isize,
  /// Where it is on screen, or a minimized one would be restored to.
  screen_rect: RectF,
  is_minimized: bool,
  is_hidden_tab: bool,
}

impl Placed {
  fn of(window: &SceneWindow) -> Self {
    Self {
      hwnd: window.preview.hwnd,
      screen_rect: window.preview.screen_rect,
      is_minimized: window.is_minimized,
      is_hidden_tab: window.is_hidden_tab,
    }
  }
}

/// Where a scene's windows settle, by position, and the crop each preview
/// takes there, if a new one; with the band the scene's shelf takes and
/// the room its workspace is laid out in, while it is.
#[derive(Debug, PartialEq)]
struct Placement {
  rects: Vec<Settled>,
  crops: Vec<Option<RectF>>,
  shelf: Option<(RectF, &'static str)>,
  room: Option<RectF>,
}

impl Placement {
  /// Crops `scene`'s previews and notes its shelf and room as it has
  /// them. Returns where each window settles.
  fn apply(self, scene: &mut Scene) -> Vec<Settled> {
    for (window, crop) in scene.windows.iter_mut().zip(self.crops) {
      if let Some(crop) = crop {
        window.preview.tile.crop = crop;
      }
    }
    scene.shelf = self.shelf;
    scene.room = self.room;
    self.rects
  }
}

/// Whether `window` goes on the shelf, as `placing` has minimized windows
/// and a search's misses.
fn is_shelved(
  window: &Placed,
  placing: &Placing,
  focused: &Focused,
) -> bool {
  let misses = placing.search == OverviewExposeSearch::Shelf
    && focused.misses(window.hwnd);
  misses || (placing.shelves_minimized && window.is_minimized)
}

/// Where a scene's `windows` settle while it is shown: spread as
/// `placing` has it, while the layout or a search spreads them, or else
/// as laid out, `content` (what of the workspace it shows, in screen
/// coordinates) fitted in the room the shelf leaves. `None` for a window
/// not shown, e.g. a stack's other tab where they aren't spread.
fn place(
  windows: &[Placed],
  content: &RectF,
  placing: &Placing,
  focused: &Focused,
) -> Placement {
  let spreads = placing.spreads
    || (placing.search == OverviewExposeSearch::Spread
      && focused.matches.is_some());
  if spreads {
    let (rects, shelf) = spread_windows(windows, placing, focused);
    let crops = rects.iter().map(|rect| rect.map(|_| WHOLE)).collect();
    return Placement {
      rects,
      crops,
      shelf,
      room: None,
    };
  }

  let mut rects = vec![None; windows.len()];
  let shelved = windows
    .iter()
    .enumerate()
    .filter(|(_, window)| {
      !window.is_hidden_tab && is_shelved(window, placing, focused)
    })
    .collect::<Vec<_>>();
  let (room, shelf) = shelve(&shelved, placing, focused, &mut rects);

  let view = CardView::fitted(content, &room);
  let mut crops = vec![None; windows.len()];
  for ((window, settled), crop) in
    windows.iter().zip(&mut rects).zip(&mut crops)
  {
    if settled.is_some() {
      *crop = Some(WHOLE);
      continue;
    }
    // Laid out, a stack shows its shown tab only, and a minimized window
    // has no place.
    if window.is_hidden_tab || window.is_minimized {
      continue;
    }
    if let Some(tile) = view.tile(&window.screen_rect) {
      *crop = Some(tile.crop);
      *settled = Some((tile.rect, 1.0));
    }
  }

  enlarge(&mut rects, windows, focused.peeked, &placing.view);
  Placement {
    rects,
    crops,
    shelf,
    room: Some(room),
  }
}

/// Where each window of a scene landing on close settles: as laid out,
/// given its `tiles`, with neither shelf nor peek. With `whole`, a window
/// reaching past what the scene shows shows whole, as when landing from
/// spread windows: cropped then, it would stretch. `None` for a stack's
/// other tabs and minimized windows.
fn landing_rects(
  scene: &mut Scene,
  tiles: &[Option<Tile>],
  whole: bool,
) -> Vec<Settled> {
  scene.shelf = None;
  scene
    .windows
    .iter_mut()
    .zip(tiles)
    .map(|(window, tile)| {
      let tile = tile.as_ref()?;
      let (rect, crop) = if whole {
        (tile.whole(), WHOLE)
      } else {
        (tile.rect, tile.crop)
      };
      window.preview.tile.crop = crop;
      (!window.is_hidden_tab && !window.is_minimized)
        .then_some((rect, 1.0))
    })
    .collect()
}

/// Where spread windows show each of `windows`, every tab of a stack and
/// minimized window a window of its own. During a search, as `placing`'s
/// search mode has it: the matches alone, all of them, or the misses on
/// the shelf; `search_strength` dims the misses shown. Minimized windows
/// go on the shelf too if `placing` has them there. A peeked window shows
/// enlarged, the rest dimmed. `None` for a window left out. Also returns
/// the band the shelf takes, and its label.
fn spread_windows(
  windows: &[Placed],
  placing: &Placing,
  focused: &Focused,
) -> (Vec<Settled>, Option<(RectF, &'static str)>) {
  let candidates = windows.iter().enumerate().filter(|(_, window)| {
    placing.search != OverviewExposeSearch::Spread
      || !focused.misses(window.hwnd)
  });
  let (shelved, shown): (Vec<_>, Vec<_>) = candidates
    .partition(|(_, window)| is_shelved(window, placing, focused));

  let mut rects = vec![None; windows.len()];
  let (room, band) = shelve(&shelved, placing, focused, &mut rects);

  let screen_rects = shown
    .iter()
    .map(|(_, window)| window.screen_rect)
    .collect::<Vec<_>>();
  let slots = arrange(&screen_rects, &room, &placing.how);
  for ((index, _), slot) in shown.iter().zip(slots) {
    rects[*index] = Some((slot, 1.0));
  }

  enlarge(&mut rects, windows, focused.peeked, &placing.view);
  (rects, band)
}

/// Puts `shelved` (windows by their position in `rects`) on the shelf
/// along the bottom of `placing`'s area, if any, under a label saying
/// what they are. Returns the room left above it, and the band it takes
/// with its label.
fn shelve(
  shelved: &[(usize, &Placed)],
  placing: &Placing,
  focused: &Focused,
  rects: &mut [Settled],
) -> (RectF, Option<(RectF, &'static str)>) {
  if shelved.is_empty() {
    return (placing.area, None);
  }
  let screen_rects = shelved
    .iter()
    .map(|(_, window)| window.screen_rect)
    .collect::<Vec<_>>();
  let shelf = shelf(
    &screen_rects,
    &placing.area,
    placing.how.gap,
    placing.shelf.height,
    placing.shelf.label,
  );
  for ((index, _), rect) in shelved.iter().zip(shelf.rects) {
    if let Some(settled) = rects.get_mut(*index) {
      *settled = Some((rect, 1.0));
    }
  }
  let has_misses = shelved
    .iter()
    .any(|(_, window)| focused.misses(window.hwnd));
  let label = if has_misses {
    MISSES_LABEL
  } else {
    SHELF_LABEL
  };
  (shelf.room, Some((shelf.band, label)))
}

/// Enlarges window `peeked` of `windows`, if shown, to most of `view`,
/// dimming the rest shown.
fn enlarge(
  rects: &mut [Settled],
  windows: &[Placed],
  peeked: Option<isize>,
  view: &RectF,
) {
  let Some(peeked) = peeked.and_then(|hwnd| {
    windows.iter().position(|window| window.hwnd == hwnd)
  }) else {
    return;
  };
  if rects.get(peeked).is_none_or(Option::is_none) {
    return;
  }
  for (index, settled) in rects.iter_mut().enumerate() {
    if let Some((rect, strength)) = settled {
      if index == peeked {
        *rect = peek_rect(&windows[index].screen_rect, view);
        *strength = 1.0;
      } else {
        *strength *= PEEK_DIM;
      }
    }
  }
}

/// Where a window at `screen_rect` shows while peeked at: as large as
/// `PEEK_SHARE` of `view` allows, no larger than it is, in its middle.
fn peek_rect(screen_rect: &RectF, view: &RectF) -> RectF {
  let scale = (view.w * PEEK_SHARE.0 / screen_rect.w.max(1.0))
    .min(view.h * PEEK_SHARE.1 / screen_rect.h.max(1.0))
    .min(1.0);
  let (w, h) = (screen_rect.w * scale, screen_rect.h * scale);
  let (cx, cy) = view.center();
  RectF::new(cx - w / 2.0, cy - h / 2.0, w, h)
}

/// The windows of `workspace` a search matches, which the exposé
/// spreads alone: `None` without a query, or with no match, which leaves
/// every window spread.
fn search_matches(
  workspace: &OverviewWorkspace,
  focus: &ScreenFocus,
) -> Option<Vec<isize>> {
  if focus.query.is_empty() {
    return None;
  }
  let matches = workspace
    .windows
    .iter()
    .filter(|window| focus.is_match(window))
    .map(|window| window.hwnd)
    .collect::<Vec<_>>();
  (!matches.is_empty()).then_some(matches)
}

/// How strongly a search lets window `hwnd` of `workspace` show: faint
/// while it passes the window by, unless the window is lifted, which
/// shows it faint already (see `lifted_opacity`).
fn search_strength(
  workspace: &OverviewWorkspace,
  focus: &ScreenFocus,
  hwnd: isize,
) -> f32 {
  let misses = !focus.query.is_empty()
    && focus.floating != Some(hwnd)
    && !workspace
      .window(hwnd)
      .is_some_and(|window| focus.is_match(window));
  if misses {
    SEARCH_MISS_OPACITY
  } else {
    1.0
  }
}

/// Where each of `scene`'s windows shows with its workspace laid out
/// over `area`, as `frame` shows the workspace and `strip` has it.
fn scene_tiles(
  scene: &Scene,
  workspace: &OverviewWorkspace,
  frame: &ScreenFrame,
  strip: OverviewStripView,
  area: &RectF,
) -> Vec<Option<Tile>> {
  let view =
    CardView::fitted(&scene_content(workspace, frame, strip), area);
  scene
    .windows
    .iter()
    .map(|window| view.tile(&window.preview.screen_rect))
    .collect()
}

/// Where each of `scene`'s windows shows on its card, of the card's
/// `tiles`, for a list's scene, which lifts off its card.
fn card_tiles(
  scene: &Scene,
  tiles: Option<&Vec<(isize, Tile)>>,
) -> Vec<Option<Tile>> {
  scene
    .windows
    .iter()
    .map(|window| {
      tiles?
        .iter()
        .find(|(hwnd, _)| *hwnd == window.preview.hwnd)
        .map(|(_, tile)| *tile)
    })
    .collect()
}

/// The windows a search gathers in `home`'s room, as positions of a
/// scene and of its window: every window of `home`, and the matches of
/// the other scenes, which `matches` holds by scene.
fn gathered_windows(
  scenes: &[Scene],
  matches: &[Option<Vec<isize>>],
  home: usize,
) -> Vec<(usize, usize)> {
  scenes
    .iter()
    .enumerate()
    .flat_map(|(index, scene)| {
      let matches =
        matches.get(index).and_then(Option::as_deref).unwrap_or(&[]);
      scene
        .windows
        .iter()
        .enumerate()
        .filter(move |(_, window)| {
          index == home || matches.contains(&window.preview.hwnd)
        })
        .map(move |(position, _)| (index, position))
    })
    .collect()
}

impl Screen {
  /// Builds each workspace's scene, keeping the windows still on it.
  /// Returns whether a window came, went or moved over or under another,
  /// which calls for registering the thumbnails anew.
  pub(super) fn rebuild_scenes(&mut self) -> bool {
    let Some(frame) = &self.frame else {
      return false;
    };

    let mut old = std::mem::take(&mut self.scenes);
    let mut is_changed = old.iter().map(|scene| scene.name.as_str()).ne(
      frame
        .workspaces
        .iter()
        .map(|workspace| workspace.name.as_str()),
    );
    let origin = (self.area.x, self.area.y);

    self.scenes = frame
      .workspaces
      .iter()
      .map(|workspace| {
        let previous = old
          .iter()
          .position(|scene| scene.name == workspace.name)
          .map_or_else(Scene::default, |position| {
            std::mem::take(&mut old[position])
          });

        let (scene, is_scene_changed) =
          Scene::rebuild(previous, workspace, origin, |window| {
            screen_rect(workspace, window)
          });
        is_changed |= is_scene_changed;
        scene
      })
      .collect();

    is_changed
  }

  /// Where card `index` shows each of its windows now, in the activities,
  /// before the camera.
  fn miniature_rects(&self, index: usize) -> Vec<(isize, RectF)> {
    let Some(card) = self.cards.get(index) else {
      return Vec::new();
    };

    let placement = card.placement();
    card
      .previews
      .iter()
      .map(|preview| {
        (
          preview.hwnd,
          placement.map(&card.metrics, &preview.tile.rect),
        )
      })
      .collect()
  }

  /// Where each card of a list shows its windows once it settles, before
  /// the camera: its scene lifts off it, landing on, flying out of and
  /// going back into those as the card moves with the list. `None`
  /// outside a list.
  fn lifted_tiles(&self) -> Option<Vec<Vec<(isize, Tile)>>> {
    if !self.focus.layout.is_list() {
      return None;
    }

    let cards = self.cards.iter().map(|card| {
      let placement = layout::Placement::new(
        card.cx.target,
        card.cy.target,
        card.scale.target,
      );
      card
        .previews
        .iter()
        .map(|preview| {
          let tile = Tile {
            rect: placement.map(&card.metrics, &preview.tile.rect),
            crop: preview.tile.crop,
          };
          (preview.hwnd, tile)
        })
        .collect()
    });
    Some(cards.collect())
  }

  /// Where each card shows its windows for its scene to go back into:
  /// where it settles in a list, of `lifted` (see `lifted_tiles`), else
  /// where it is now.
  fn miniatures(
    &self,
    lifted: Option<&[Vec<(isize, Tile)>]>,
  ) -> Vec<Vec<(isize, RectF)>> {
    match lifted {
      Some(cards) => cards
        .iter()
        .map(|tiles| {
          tiles
            .iter()
            .map(|(hwnd, tile)| (*hwnd, tile.rect))
            .collect()
        })
        .collect(),
      None => (0..self.cards.len())
        .map(|index| self.miniature_rects(index))
        .collect(),
    }
  }

  /// Puts the selected workspace's scene windows where its card shows
  /// them now, so they fly on from there at `pace`. With `keep_shown`,
  /// those still showing (e.g. on their way back into the card) carry on
  /// from where they are instead.
  pub(super) fn seed_scene_from_card(
    &mut self,
    keep_shown: bool,
    pace: &OverviewPace,
  ) {
    let selected = self.focus.selected;
    self.scene_shown = Some(selected);
    let rects = self.miniature_rects(selected);
    let Some(scene) = self.scenes.get_mut(selected) else {
      return;
    };

    for window in &mut scene.windows {
      if keep_shown && window.alpha() > 0.05 {
        continue;
      }
      let rect = rects
        .iter()
        .find(|(hwnd, _)| *hwnd == window.preview.hwnd)
        .map(|(_, rect)| *rect);
      if let Some(rect) = rect {
        window.show_from(&rect, pace);
      }
    }
  }

  /// How the shown workspace changes over: as the style has it, but in a
  /// list, whose scenes lift off their cards and go back into them.
  fn switch_style(&self) -> Option<OverviewSwitchStyle> {
    let style = self.style()?.switch_style;
    Some(if self.focus.layout.is_list() {
      OverviewSwitchStyle::Miniature
    } else {
      style
    })
  }

  /// Brings the selected workspace's scene windows on at `pace` as
  /// `style` has a newly shown workspace come in, from `previous`, the one
  /// shown until now: sliding in from its side, or fading in in place.
  /// Those still showing (e.g. on their way out) carry on from where they
  /// are.
  fn seed_scene(
    &mut self,
    style: OverviewSwitchStyle,
    previous: Option<usize>,
    slide: (f32, f32),
    pace: &OverviewPace,
  ) {
    // A list's card hides its windows as its scene shows them, so they
    // lift off it, zooming into it too.
    if self.focus.layout.is_list() {
      self.seed_scene_from_card(true, pace);
      return;
    }
    let selected = self.focus.selected;
    // Zooming into it, its windows come in where they land, with the
    // zoom, rather than from the side.
    if self.closing_card().is_some() {
      self.scene_shown = Some(selected);
      if let Some(scene) = self.scenes.get_mut(selected) {
        for window in &mut scene.windows {
          if window.alpha() <= 0.05 {
            let target = window.target();
            window.appear_from(&target, pace);
          }
        }
      }
      return;
    }
    if style == OverviewSwitchStyle::Miniature {
      self.seed_scene_from_card(true, pace);
      return;
    }

    self.scene_shown = Some(selected);
    let offset = match (style, previous) {
      (OverviewSwitchStyle::Slide, Some(previous)) => {
        slide_offset(slide, selected.cmp(&previous))
      }
      _ => (0.0, 0.0),
    };

    let Some(scene) = self.scenes.get_mut(selected) else {
      return;
    };
    for window in &mut scene.windows {
      if window.alpha() <= 0.05 {
        let from = window.target().translate(offset.0, offset.1);
        window.appear_from(&from, pace);
      }
    }
  }

  /// Sends each scene's windows at `pace` where the layout shows them:
  /// the selected workspace's in place, brought on as the style's switch
  /// has it when it was just selected, and the others sent off that way
  /// and faded out.
  pub(super) fn retarget_scenes(
    &mut self,
    snap: bool,
    pace: &OverviewPace,
  ) {
    let Some(style) = self.switch_style() else {
      return;
    };

    if self.hold_for_pick(snap, pace)
      || self.retarget_gathering(snap, pace)
    {
      return;
    }

    let selected = self.focus.selected;
    let previous = self.scene_shown;
    let slide = self.slide(style);

    let is_switched = previous != Some(selected);
    if snap {
      self.scene_shown = Some(selected);
    }

    let lifts_off = self.lifted_tiles();
    let miniatures = self.miniatures(lifts_off.as_deref());
    let closing = self.closing_card();
    let spreads = self.focus.layout.spreads_windows();
    // Opening, spread windows fly out of where they are on screen.
    let flies_out =
      spreads && snap && self.zoom.is_some() && closing.is_none();
    let Some(frame) = &self.frame else {
      return;
    };
    let scene_area = self.scene_area;
    let strip = self.strip();
    let placing = self.placing(frame);

    // Opening, they fly out one after another, out from the focused one,
    // each popping as its turn comes. Flying out as one, none pops: all
    // growing at once only pushes each into its neighbours' gaps.
    let stagger_ms = to_ms(frame.style.effects.stagger_ms);
    let stagger = (flies_out && stagger_ms > 0.0)
      .then(|| (stagger_ms, to_ms(frame.style.open_duration_ms) / 2.0));

    for (index, (scene, workspace)) in
      self.scenes.iter_mut().zip(&frame.workspaces).enumerate()
    {
      // Zooming into another workspace, this one fades where it is. Out
      // of sight and staying so, where it would settle is worked out once
      // it's selected: spreading every workspace's windows on each open
      // held up the zoom's start.
      if closing.is_some_and(|closing| closing != index) {
        scene.fade_in_place(pace, snap);
        continue;
      } else if index != selected && !scene.is_seen() {
        scene.keep_hidden(pace, snap);
        continue;
      }

      let offset = slide_offset(slide, index.cmp(&selected));
      let alpha = if index == selected { 1.0 } else { 0.0 };

      let tiles = match &lifts_off {
        Some(cards) => card_tiles(scene, cards.get(index)),
        None => scene_tiles(scene, workspace, frame, strip, &scene_area),
      };

      // A scene being zoomed into lands as laid out, where the real
      // windows are, whole if they were spread.
      let rects = if closing == Some(index) {
        let whole = scene.room.is_none();
        landing_rects(scene, &tiles, whole)
      } else {
        let matches = search_matches(workspace, &self.focus);
        let focused = Focused {
          matches: matches.as_deref(),
          peeked: self.focus.peeked,
        };
        let content = scene_content(workspace, frame, strip);
        let placed =
          scene.windows.iter().map(Placed::of).collect::<Vec<_>>();
        place(&placed, &content, &placing, &focused).apply(scene)
      };

      for ((window, rect), tile) in
        scene.windows.iter_mut().zip(rects).zip(&tiles)
      {
        if flies_out {
          start_flight(window, rect, tile.as_ref(), offset, alpha, pace);
        }
        let miniature = miniature_of(&miniatures, index, window);
        let into_miniature =
          style == OverviewSwitchStyle::Miniature && index != selected;

        let snap = snap && !flies_out;
        match (rect, miniature) {
          (_, Some(miniature)) if into_miniature => {
            window.retarget(&miniature, alpha, pace, snap);
          }
          (Some((rect, strength)), _) => {
            let search =
              search_strength(workspace, &self.focus, window.preview.hwnd);
            window.retarget(
              &rect.translate(offset.0, offset.1),
              alpha * strength * search,
              pace,
              snap,
            );
          }
          (None, _) => {
            let target = window.target();
            window.retarget(&target, 0.0, pace, snap);
          }
        }
      }

      if let (Some(stagger), true) = (stagger, index == selected) {
        let pop = frame.style.switch_pace();
        stagger_flight(scene, frame.focused_window, stagger, pop);
      }
    }

    // Once its windows head where they settle, so that is where they come
    // in toward.
    if is_switched && !snap {
      self.seed_scene(style, previous, slide, pace);
    }

    self.retarget_workspace_rect(snap, pace);
  }

  /// While the WM carries out a sent pick, holds every scene still but
  /// for fading out at `pace` where they are those that won't land.
  /// Returns whether it does.
  fn hold_for_pick(&mut self, snap: bool, pace: &OverviewPace) -> bool {
    let Some(card) =
      self.picked_card.filter(|_| self.closing_card().is_none())
    else {
      return false;
    };
    for (index, scene) in self.scenes.iter_mut().enumerate() {
      if index != card {
        scene.fade_in_place(pace, snap);
      }
    }
    true
  }

  /// Sends every scene's windows at `pace` where a search gathers them,
  /// while it gathers the matches of every workspace. Returns whether it
  /// does.
  fn retarget_gathering(
    &mut self,
    snap: bool,
    pace: &OverviewPace,
  ) -> bool {
    let Some(home) = self.sync_gather_home() else {
      return false;
    };
    // Kept as the one shown, so the workspace selected meanwhile comes in
    // from it once the gathering ends.
    self.scene_shown = Some(home);
    self.retarget_gathered(home, snap, pace);
    self.retarget_workspace_rect(snap, pace);
    true
  }

  /// The workspace whose room a search gathers the matches of every
  /// workspace in (`search_scope: all`), spreading them, while it has
  /// any: the one shown as the gathering began, which stepping through
  /// the matches leaves in place. Notes it, or that none gathers.
  fn sync_gather_home(&mut self) -> Option<usize> {
    let gathers = self.focus.layout.has_scene()
      && self.closing_card().is_none()
      && self.focus.layout.layout.search_scope
        == OverviewExposeSearchScope::All
      && self
        .workspaces()
        .iter()
        .any(|workspace| search_matches(workspace, &self.focus).is_some());

    let home = gathers
      .then(|| {
        self
          .gathering_in()
          .or(self.scene_shown)
          .unwrap_or(self.focus.selected)
      })
      .filter(|home| *home < self.scenes.len());

    self.gather_home = home
      .and_then(|home| self.workspaces().get(home))
      .map(|workspace| workspace.name.clone());
    home
  }

  /// The workspace whose room a search gathers every workspace's matches
  /// in, while it does.
  pub(super) fn gathering_in(&self) -> Option<usize> {
    let name = self.gather_home.as_ref()?;
    self
      .workspaces()
      .iter()
      .position(|workspace| workspace.name == *name)
  }

  /// Sends every scene's windows at `pace` where a search gathers them in
  /// `home`'s room: `home`'s own as the search mode has them, every other
  /// workspace's matches with them, and the rest hidden.
  fn retarget_gathered(
    &mut self,
    home: usize,
    snap: bool,
    pace: &OverviewPace,
  ) {
    let Some(frame) = &self.frame else {
      return;
    };
    let placing = self.placing(frame);
    let matches = frame
      .workspaces
      .iter()
      .map(|workspace| search_matches(workspace, &self.focus))
      .collect::<Vec<_>>();
    let all = matches
      .iter()
      .flatten()
      .flatten()
      .copied()
      .collect::<Vec<_>>();
    let focused = Focused {
      matches: Some(&all),
      peeked: self.focus.peeked,
    };

    let members = gathered_windows(&self.scenes, &matches, home);
    let (rects, band) = {
      let windows = members
        .iter()
        .map(|&(scene, window)| {
          Placed::of(&self.scenes[scene].windows[window])
        })
        .collect::<Vec<_>>();
      spread_windows(&windows, &placing, &focused)
    };

    let mut targets = self
      .scenes
      .iter()
      .map(|scene| vec![None; scene.windows.len()])
      .collect::<Vec<_>>();
    for (&(scene, window), rect) in members.iter().zip(rects) {
      targets[scene][window] = rect;
    }

    for (index, ((scene, targets), workspace)) in self
      .scenes
      .iter_mut()
      .zip(targets)
      .zip(&frame.workspaces)
      .enumerate()
    {
      scene.shelf = if index == home { band } else { None };
      scene.room = None;

      for (window, target) in scene.windows.iter_mut().zip(targets) {
        let Some((rect, strength)) = target else {
          let target = window.target();
          window.retarget(&target, 0.0, pace, snap);
          continue;
        };

        window.preview.tile.crop = WHOLE;
        let is_unseen = window.alpha() <= 0.05;
        let search =
          search_strength(workspace, &self.focus, window.preview.hwnd);
        window.retarget(&rect, strength * search, pace, snap);
        // Fades in where it settles, rather than flying in from wherever
        // its workspace left it.
        if is_unseen && !snap {
          window.appear_from(&rect, pace);
        }
      }
    }
  }

  /// Where `style` has a later workspace's scene wait beside the shown
  /// one, along the way the row runs: a full slide clears the scene; a
  /// fade stays in place. A list's scenes wait on their cards.
  fn slide(&self, style: OverviewSwitchStyle) -> (f32, f32) {
    if self.focus.layout.is_list() {
      return (0.0, 0.0);
    }
    let is_column = matches!(
      self.scene_chrome().side,
      OverviewRowSide::Left | OverviewRowSide::Right
    );
    let along = |distance: f32| {
      if is_column {
        (0.0, distance)
      } else {
        (distance, 0.0)
      }
    };
    let (area, view) = if is_column {
      (self.scene_area.h, self.metrics.view.1)
    } else {
      (self.scene_area.w, self.metrics.view.0)
    };
    match style {
      OverviewSwitchStyle::Slide => {
        along(area + self.metrics.px(SLIDE_GAP))
      }
      OverviewSwitchStyle::Fade => (0.0, 0.0),
      OverviewSwitchStyle::Miniature => along(view * 0.12),
    }
  }

  /// How the layout places a scene of `frame` over the scene area.
  fn placing(&self, frame: &ScreenFrame) -> Placing {
    let layout = &self.focus.layout.layout;
    Placing {
      area: self.scene_area,
      spreads: self.focus.layout.spreads_windows(),
      how: Arrangement {
        style: layout.arrange,
        gap: self.metrics.px(layout.window_gap.max(0.0)),
        largest: layout.clamped_max_size(),
        small_window_boost: layout.clamped_grow_small_windows(),
        readable_floor: layout.clamped_rows_below(),
        work: RectF::from_rect(&frame.rect),
      },
      shelf: ShelfLook {
        height: self.metrics.px(SHELF_HEIGHT),
        label: to_f32_size(note_size(
          SHELF_LABEL,
          &frame.style,
          self.metrics.scale_factor,
        ))
        .1,
      },
      shelves_minimized: layout.minimized_windows
        == OverviewExposeMinimized::Shelf,
      search: layout.search_style,
      view: RectF::new(0.0, 0.0, self.metrics.view.0, self.metrics.view.1),
    }
  }

  /// Sends the shown workspace's working area at `pace` where the scene
  /// lays it out (a scrolling workspace's whole strip reaches past it),
  /// in the room its shelf leaves, holding still for a zoom.
  fn retarget_workspace_rect(&mut self, snap: bool, pace: &OverviewPace) {
    let strip = self.strip();
    let Some(frame) = &self.frame else {
      return;
    };
    let selected = self.focus.selected;
    let shown = frame
      .workspaces
      .get(selected)
      .filter(|_| self.closing_card().is_none());
    let room = self
      .scenes
      .get(selected)
      .and_then(|scene| scene.room)
      .unwrap_or(self.scene_area);
    if let (true, Some(overlays), Some(shown)) =
      (self.focus.layout.has_scene(), &mut self.overlays, shown)
    {
      let content = scene_content(shown, frame, strip);
      let area = CardView::fitted(&content, &room)
        .map(&RectF::from_rect(&frame.rect));
      overlays.workspace_rect.aim(&area, pace, snap);
    }
  }
}

/// How long, in ms, each window whose middle is at `centers` holds still
/// before flying out: `stagger_ms` after the one before, from window
/// `from` outward (else from their middle), all within `within_ms`.
fn ripple_delays(
  centers: &[(f32, f32)],
  from: Option<usize>,
  stagger_ms: f32,
  within_ms: f32,
) -> Vec<f32> {
  if centers.len() < 2 || stagger_ms <= 0.0 {
    return vec![0.0; centers.len()];
  }
  #[allow(clippy::cast_precision_loss)]
  let count = centers.len() as f32;
  let origin = from.map_or_else(
    || {
      let (x, y) = centers
        .iter()
        .fold((0.0, 0.0), |(sx, sy), (x, y)| (sx + x, sy + y));
      (x / count, y / count)
    },
    |index| centers[index],
  );
  let distance = |(x, y): (f32, f32)| (x - origin.0).hypot(y - origin.1);

  let mut order = (0..centers.len()).collect::<Vec<_>>();
  order.sort_by(|&a, &b| {
    distance(centers[a])
      .total_cmp(&distance(centers[b]))
      .then(a.cmp(&b))
  });
  let step = stagger_ms.min(within_ms.max(0.0) / (count - 1.0));
  let mut delays = vec![0.0; centers.len()];
  for (rank, index) in order.into_iter().enumerate() {
    #[allow(clippy::cast_precision_loss)]
    let rank = rank as f32;
    delays[index] = rank * step;
  }
  delays
}

/// Starts `window` where it flies out of on open, shifted by `offset`:
/// where it is on screen (its `tile`, whole, as the exposé shows it, so a
/// column reaching past the screen's edge isn't squeezed into the part on
/// screen) at `alpha`, or, minimized and so nowhere on screen, unseen
/// where it settles (`rect`), to fade in there.
fn start_flight(
  window: &mut SceneWindow,
  rect: Settled,
  tile: Option<&Tile>,
  offset: (f32, f32),
  alpha: f32,
  pace: &OverviewPace,
) {
  let from = if window.is_minimized {
    rect.map(|(rect, _)| (rect, 0.0))
  } else {
    let shown = if window.is_hidden_tab { 0.0 } else { alpha };
    tile.map(|tile| (tile.whole(), shown))
  };
  if let Some((rect, alpha)) = from {
    window.retarget(
      &rect.translate(offset.0, offset.1),
      alpha,
      pace,
      true,
    );
  }
}

/// Holds each of `scene`'s windows back before it flies out, one after
/// another out from `focused`: `stagger_ms` apart, all within
/// `within_ms`, each popping at `pop` as it goes.
fn stagger_flight(
  scene: &mut Scene,
  focused: Option<isize>,
  (stagger_ms, within_ms): (f32, f32),
  pop: OverviewSpringPace,
) {
  let centers = scene
    .windows
    .iter()
    .map(|window| window.preview.screen_rect.center())
    .collect::<Vec<_>>();
  let from = focused.and_then(|hwnd| {
    scene
      .windows
      .iter()
      .position(|window| window.preview.hwnd == hwnd)
  });
  let delays = ripple_delays(&centers, from, stagger_ms, within_ms);
  for (window, delay) in scene.windows.iter_mut().zip(delays) {
    window.hold_for(delay / 1000.0, pop);
  }
}

/// Where card `index` shows `window` now, of every card's `miniatures`.
fn miniature_of(
  miniatures: &[Vec<(isize, RectF)>],
  index: usize,
  window: &SceneWindow,
) -> Option<RectF> {
  miniatures.get(index).and_then(|rects| {
    rects
      .iter()
      .find(|(hwnd, _)| *hwnd == window.preview.hwnd)
      .map(|(_, rect)| *rect)
  })
}

/// `slide` one way or the other, for a workspace that `order` puts
/// before, at or after the shown one.
fn slide_offset(slide: (f32, f32), order: Ordering) -> (f32, f32) {
  match order {
    Ordering::Less => (-slide.0, -slide.1),
    Ordering::Equal => (0.0, 0.0),
    Ordering::Greater => slide,
  }
}

#[cfg(test)]
mod tests {
  use super::{
    gathered_windows, peek_rect, place, ripple_delays, scene_window_shown,
    Focused, Placed, Placing, ShelfLook, MISSES_LABEL, PEEK_DIM,
    PEEK_SHARE, SHELF_LABEL, WHOLE,
  };
  use crate::{
    overview::{
      expose::Arrangement,
      layout::{RectF, Tile},
      scene::{Scene, SceneWindow},
      thumbnails::Preview,
    },
    OverviewExposeArrange, OverviewExposeSearch, OverviewSpringPace,
  };

  const SCREEN: RectF = RectF::new(0.0, 0.0, 1920.0, 1080.0);

  /// Two windows side by side on `SCREEN`, a minimized one and a stack's
  /// other tab.
  fn placed() -> [Placed; 4] {
    let window = |hwnd, x, is_minimized, is_hidden_tab| Placed {
      hwnd,
      screen_rect: RectF::new(x, 0.0, 960.0, 1080.0),
      is_minimized,
      is_hidden_tab,
    };
    [
      window(1, 0.0, false, false),
      window(2, 960.0, false, false),
      window(3, 0.0, true, false),
      window(4, 960.0, false, true),
    ]
  }

  /// Laid-out windows over a scene area inside `SCREEN`, searches shown
  /// as `search`, minimized windows shelved if `shelves`.
  fn laid_out(search: OverviewExposeSearch, shelves: bool) -> Placing {
    Placing {
      area: RectF::new(100.0, 100.0, 1720.0, 880.0),
      how: Arrangement {
        style: OverviewExposeArrange::Grid,
        gap: 24.0,
        largest: 0.94,
        small_window_boost: 0.0,
        readable_floor: 0.0,
        work: SCREEN,
      },
      spreads: false,
      shelf: ShelfLook {
        height: 96.0,
        label: 20.0,
      },
      shelves_minimized: shelves,
      search,
      view: SCREEN,
    }
  }

  const NO_SEARCH: Focused = Focused {
    matches: None,
    peeked: None,
  };

  #[test]
  fn laid_out_windows_show_as_on_screen_fitted_in_the_room() {
    let placing = laid_out(OverviewExposeSearch::Spread, false);
    let placement = place(&placed(), &SCREEN, &placing, &NO_SEARCH);

    let [Some((left, _)), Some((right, _)), None, None] =
      placement.rects[..]
    else {
      panic!("{:?}", placement.rects);
    };
    // Side by side, filling the area's height.
    assert!((left.h - 880.0).abs() < 0.01, "{left:?}");
    assert!((right.x - left.right()).abs() < 0.01);
    assert_eq!(placement.room, Some(placing.area));
    assert_eq!(placement.shelf, None);
  }

  #[test]
  fn laid_out_windows_make_room_for_a_shelf_of_minimized_ones() {
    let placing = laid_out(OverviewExposeSearch::Spread, true);
    let placement = place(&placed(), &SCREEN, &placing, &NO_SEARCH);

    let (band, label) = placement.shelf.expect("a shelf");
    assert_eq!(label, SHELF_LABEL);
    let room = placement.room.expect("laid out");
    assert!(room.bottom() <= band.y, "{room:?} {band:?}");

    let minimized = placement.rects[2].expect("on the shelf").0;
    assert!((minimized.bottom() - placing.area.bottom()).abs() < 0.01);
    assert_eq!(placement.crops[2], Some(WHOLE));
    for (rect, _) in placement.rects[..2].iter().flatten() {
      assert!(rect.bottom() <= room.bottom() + 0.01, "{rect:?}");
    }
    assert_eq!(placement.rects[3], None);
  }

  #[test]
  fn a_search_spreads_laid_out_windows_matches_alone() {
    let placing = laid_out(OverviewExposeSearch::Spread, false);
    let focused = Focused {
      matches: Some(&[2]),
      peeked: None,
    };
    let placement = place(&placed(), &SCREEN, &placing, &focused);

    assert_eq!(placement.room, None);
    assert!(placement.rects[0].is_none());
    assert!(placement.rects[1].is_some());
    assert_eq!(placement.crops[1], Some(WHOLE));
    // A miss fades out where it is, cropped as it was.
    assert_eq!(placement.crops[0], None);
  }

  #[test]
  fn a_dimming_search_leaves_laid_out_windows_in_place() {
    let placing = laid_out(OverviewExposeSearch::Dim, false);
    let focused = Focused {
      matches: Some(&[2]),
      peeked: None,
    };
    assert_eq!(
      place(&placed(), &SCREEN, &placing, &focused),
      place(&placed(), &SCREEN, &placing, &NO_SEARCH)
    );
  }

  #[test]
  fn a_shelving_search_shelves_the_misses_of_laid_out_windows() {
    let placing = laid_out(OverviewExposeSearch::Shelf, false);
    let focused = Focused {
      matches: Some(&[2]),
      peeked: None,
    };
    let placement = place(&placed(), &SCREEN, &placing, &focused);

    let (band, label) = placement.shelf.expect("a shelf");
    assert_eq!(label, MISSES_LABEL);
    let miss = placement.rects[0].expect("on the shelf").0;
    assert!(miss.y >= band.y, "{miss:?} {band:?}");
    let room = placement.room.expect("laid out");
    let matched = placement.rects[1].expect("laid out").0;
    assert!(matched.bottom() <= room.bottom() + 0.01, "{matched:?}");
  }

  #[test]
  fn a_peeked_laid_out_window_grows_over_the_rest_dimmed() {
    let placing = laid_out(OverviewExposeSearch::Spread, false);
    let focused = Focused {
      matches: None,
      peeked: Some(1),
    };
    let placement = place(&placed(), &SCREEN, &placing, &focused);

    let (peeked, strength) = placement.rects[0].expect("shown");
    assert_eq!(peeked, peek_rect(&placed()[0].screen_rect, &SCREEN));
    assert!((strength - 1.0).abs() < f32::EPSILON);
    let (_, other) = placement.rects[1].expect("shown");
    assert!((other - PEEK_DIM).abs() < f32::EPSILON);
    // Still laid out, for the slab behind them.
    assert!(placement.room.is_some());
  }

  fn scene(hwnds: &[isize]) -> Scene {
    let windows = hwnds
      .iter()
      .map(|&hwnd| {
        let tile = Tile {
          rect: RectF::default(),
          crop: RectF::new(0.0, 0.0, 1.0, 1.0),
        };
        SceneWindow::new(Preview::new(hwnd, tile), (0.0, 0.0))
      })
      .collect();
    Scene {
      windows,
      ..Scene::default()
    }
  }

  /// The home workspace brings every window, for its misses to wait on
  /// its shelf; the others only their matches.
  #[test]
  fn a_search_gathers_home_whole_and_the_others_matches() {
    let scenes = [scene(&[11, 12]), scene(&[21, 22]), scene(&[31])];
    let matches = [None, Some(vec![22]), Some(vec![31])];

    assert_eq!(
      gathered_windows(&scenes, &matches, 0),
      vec![(0, 0), (0, 1), (1, 1), (2, 0)]
    );
    assert_eq!(
      gathered_windows(&scenes, &matches, 1),
      vec![(1, 0), (1, 1), (2, 0)]
    );
  }

  #[test]
  fn a_landing_window_reaches_where_it_settles_as_the_zoom_ends() {
    let preview = Preview::new(
      0,
      Tile {
        rect: RectF::default(),
        crop: RectF::new(0.0, 0.0, 1.0, 1.0),
      },
    );
    let mut window = SceneWindow::new(preview, (0.0, 0.0));
    let scene = RectF::new(200.0, 200.0, 800.0, 600.0);
    let pace = OverviewSpringPace {
      settle_ms: 300.0,
      bounce: 0.0,
    }
    .into();
    window.retarget(&scene, 1.0, &pace, false);
    window.appear_from(&scene.translate(1000.0, 0.0), &pace);

    // Where it is as the zoom sets off, faint.
    let (start, alpha) = scene_window_shown(&window, Some(1.0));
    assert_eq!(start, window.rect());
    assert!(alpha < 0.01);

    // Where it settles, at full strength, as the zoom ends, though its
    // springs haven't moved.
    let (end, alpha) = scene_window_shown(&window, Some(0.0));
    assert_eq!(end, scene);
    assert!((alpha - 1.0).abs() < f32::EPSILON);

    // Not landing, it shows where it is.
    assert_eq!(scene_window_shown(&window, None).0, window.rect());
  }

  /// The focused window flies first, the others by how far they are from
  /// it, and many of them still all start within the time given.
  #[test]
  fn windows_ripple_out_from_the_focused_one() {
    let centers = [(1500.0, 500.0), (100.0, 500.0), (900.0, 500.0)];
    let delays = ripple_delays(&centers, Some(2), 20.0, 140.0);
    assert_eq!(delays, vec![20.0, 40.0, 0.0]);

    let many = (0..15)
      .map(|index| {
        #[allow(clippy::cast_precision_loss)]
        let x = index as f32 * 100.0;
        (x, 0.0)
      })
      .collect::<Vec<_>>();
    let delays = ripple_delays(&many, Some(0), 20.0, 140.0);
    assert!((delays[14] - 140.0).abs() < 1e-3, "{delays:?}");

    assert_eq!(ripple_delays(&centers, None, 0.0, 140.0), vec![0.0; 3]);
  }

  /// A peeked window grows to most of the screen, centered, but no larger
  /// than it is.
  #[test]
  fn a_peeked_window_takes_most_of_the_screen() {
    let view = RectF::new(0.0, 0.0, 1920.0, 1080.0);
    let large = peek_rect(&RectF::new(0.0, 0.0, 2560.0, 1440.0), &view);
    assert!((large.h - 1080.0 * PEEK_SHARE.1).abs() < 0.01, "{large:?}");
    assert!(large.w <= 1920.0 * PEEK_SHARE.0 + 0.01);
    assert_eq!(large.center(), view.center());

    let small = peek_rect(&RectF::new(50.0, 50.0, 400.0, 300.0), &view);
    assert!((small.w - 400.0).abs() < 0.01, "{small:?}");
    assert_eq!(small.center(), view.center());
  }
}
