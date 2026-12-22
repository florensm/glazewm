//! One workspace's card: its wallpaper and windows at full size, clipped
//! to rounded corners and placed by its pose, with its name under it.
//!
//! A bent card is drawn as vertical strips, each a copy of its face cut to
//! its slice and turned about the vertical alone, a little more than the
//! last. The copies share every brush and property, so a bent card draws
//! no more than a flat one.

use std::{
  collections::{HashMap, HashSet},
  rc::Rc,
  time::Instant,
};

use windows::{
  core::ComInterface,
  Foundation::Numerics::Vector3,
  Win32::Foundation::{HWND, RECT},
  UI::Composition::{
    CompositionColorBrush, CompositionSurfaceBrush, ContainerVisual,
    SpriteVisual, Visual,
  },
};

use super::{
  captures::{Feed, Feeds},
  expose,
  face::Face,
  input::Direction,
  layout::{strip_width, Area, Pose, Room, STRIPS},
  motion::{size, CardHandles, CardProps, Track},
  shadow::{CardShadow, ShadowLook},
  style::{OverviewExposeKeys, OverviewLabelPosition, OverviewSearch},
  text::TextPicture,
  window_visual::{ExposeLook, WindowLook, WindowVisual},
};
use crate::{
  platform_impl::composition::{to_ui_color, with_composition_thread},
  text::Fonts,
  Color, OverviewWorkspace, Rect,
};

/// How far each strip of a bent card reaches under its neighbours, in
/// screen pixels, so no hairline shows between them. Composition softens
/// a transformed visual's edges, so meeting edges would each be half
/// see-through; reaching under covers them with drawn card instead.
const SEAM: f32 = 1.5;

/// How a screen's cards look, alike for each.
pub(super) struct CardLook {
  pub room: Room,

  /// The working area, in screen coordinates: what a card shows at full
  /// size.
  pub work: Rect,

  /// Corner radius in screen pixels.
  pub radius: f32,

  /// Height of a name, in pixels.
  pub label_size: f32,

  /// Where a name goes.
  pub label_position: OverviewLabelPosition,

  /// Color of a name.
  pub text: Color,

  /// The selected card's outline: its width in pixels and its color.
  pub outline: Option<(f32, Color)>,

  /// The shadow each card casts.
  pub shadow: Option<ShadowLook>,

  /// How its windows look on it.
  pub windows: WindowLook,
}

impl CardLook {
  /// Space between a card's edge and its name, in pixels: half the room
  /// the name leaves beside the card, or a little on it.
  pub fn label_gap(&self) -> f32 {
    if self.label_position.is_inside() {
      self.label_size * 0.4
    } else {
      (self.room.label - self.label_size * 1.5).max(0.0) / 2.0
    }
  }
}

pub(super) struct Card {
  /// Name of the workspace it shows.
  name: String,

  /// Placed by the card's pose; holds its face, or its strips if bent.
  group: ContainerVisual,

  /// Its one face, or one per strip while bent.
  faces: Vec<Face>,

  /// While bent, each strip's slice of the card, turned onto the arc,
  /// holding the face of the same index.
  strips: Vec<ContainerVisual>,

  /// The wallpaper every face shows.
  wallpaper: CompositionSurfaceBrush,

  /// Every face's outline's color.
  outline_brush: CompositionColorBrush,

  /// Under its faces while flat.
  shadow: CardShadow,

  windows: Vec<WindowVisual>,

  /// Its windows shown only as a search's hits, as minimized ones may be.
  found_only: HashSet<isize>,

  /// How its windows spread, if they do, and whether this card's are.
  expose: Option<ExposeLook>,
  is_exposed: bool,

  /// Its own size, in pixels at scale 1.
  size: (f32, f32),

  /// The windows a search finds, while searching, and how it fades and
  /// greys the rest.
  hits: Option<HashSet<isize>>,
  miss_look: (f32, f32),

  /// How its workspace's content maps onto it.
  fit: ContentFit,

  /// The "+" on a card of a workspace not active yet.
  plus_text: TextPicture,

  label: SpriteVisual,
  label_text: TextPicture,

  props: CardProps,

  /// Where it is along its last motion.
  pub track: Track,

  /// The layers it was added to, to leave on drop.
  layers: (ContainerVisual, ContainerVisual),
}

impl Card {
  /// A flat card showing `wallpaper` behind its windows, added on top of
  /// `cards`, its name on top of `labels`.
  pub fn create(
    cards: &ContainerVisual,
    labels: &ContainerVisual,
    wallpaper: &CompositionSurfaceBrush,
  ) -> crate::Result<Self> {
    let brush = wallpaper.clone();
    let (group, label, props, face, outline_brush) =
      with_composition_thread(move |compositor, _| {
        let group = compositor.CreateContainerVisual()?;
        let label = compositor.CreateSpriteVisual()?;
        let props =
          CardProps::bind(&compositor, &group.cast()?, &label.cast()?)?;
        let outline_brush = compositor.CreateColorBrush()?;
        let face = Face::create(
          &compositor,
          &group,
          &brush,
          &outline_brush,
          &props,
        )?;
        Ok((group, label, props, face, outline_brush))
      })?;
    let shadow = CardShadow::create(&props)?;
    shadow.attach(&group)?;

    cards.Children()?.InsertAtTop(&group)?;
    labels.Children()?.InsertAtTop(&label)?;

    Ok(Self {
      name: String::new(),
      group,
      faces: vec![face],
      strips: Vec::new(),
      wallpaper: wallpaper.clone(),
      outline_brush,
      shadow,
      windows: Vec::new(),
      found_only: HashSet::new(),
      expose: None,
      is_exposed: false,
      size: (0.0, 0.0),
      hits: None,
      miss_look: (0.0, 0.0),
      fit: ContentFit::default(),
      plus_text: TextPicture::new()?,
      label,
      label_text: TextPicture::new()?,
      props,
      track: Track::at_rest(Pose::real((0.0, 0.0))),
      layers: (cards.clone(), labels.clone()),
    })
  }

  pub fn name(&self) -> &str {
    &self.name
  }

  /// Shows `workspace` as `look` has it, bent into strips if `is_bent`,
  /// its windows spread if `is_exposed` and `look` has them spread.
  /// Windows it adds show by DWM thumbnails on `thumbnail_on`, if given,
  /// until their captures' first frames.
  pub fn show(
    &mut self,
    workspace: &OverviewWorkspace,
    look: &CardLook,
    (is_bent, is_exposed): (bool, bool),
    feeds: &mut Feeds,
    fonts: &mut Fonts,
    thumbnail_on: Option<HWND>,
  ) -> crate::Result<()> {
    self.name.clone_from(&workspace.name);
    let (width, height) = look.room.card;
    self.props.set_room(&look.room)?;
    self.props.set_label_position(look.label_position)?;
    self.group.SetSize(size(width, height))?;
    self.set_bent(is_bent)?;
    self.place_strips(&look.room)?;

    let (outline_width, outline_color) =
      look.outline.unwrap_or((0.0, look.text));
    self.props.set_outline_width(outline_width)?;
    self.outline_brush.SetColor(to_ui_color(outline_color))?;
    // A bent card's strips would cast a flat card's shadow.
    let shadow = look.shadow.as_ref().filter(|_| !is_bent);
    self.shadow.show(shadow, &self.props, look.room.card)?;

    self.fit = ContentFit::new(&look.work, &workspace.content_rect);
    self.props.set_fit(
      self.fit.scale,
      self.fit.offset,
      self.fit.real_offset,
    )?;
    for face in &self.faces {
      face.size(look.room.card)?;
    }
    self.size = look.room.card;
    self.expose = look.windows.expose;
    self.is_exposed = is_exposed;
    self.show_windows(
      workspace,
      &look.windows,
      feeds,
      fonts,
      thumbnail_on,
    )?;
    self.show_plus(workspace.is_new, look, fonts)?;

    let (label_width, label_height) = self.label_text.draw(
      fonts,
      &workspace.label,
      look.label_size,
      look.text,
    );
    self.label.SetBrush(self.label_text.painting().brush())?;
    #[allow(clippy::cast_precision_loss)]
    self
      .label
      .SetSize(size(label_width as f32, label_height as f32))?;
    Ok(())
  }

  /// Draws it, and its name, over the other cards and theirs.
  pub fn raise(&self) -> crate::Result<()> {
    let group: Visual = self.group.cast()?;
    let label: Visual = self.label.cast()?;
    for (layer, visual) in
      [(&self.layers.0, group), (&self.layers.1, label)]
    {
      let children = layer.Children()?;
      children.Remove(&visual)?;
      children.InsertAtTop(&visual)?;
    }
    Ok(())
  }

  /// Draws it with one face, or as strips bent by its pose's `Bend`,
  /// setting up its faces anew if that changes. Their windows go on them
  /// again as `show_windows` places them.
  fn set_bent(&mut self, is_bent: bool) -> crate::Result<()> {
    if is_bent != self.strips.is_empty() {
      return Ok(());
    }
    self.faces.clear();
    self.group.Children()?.RemoveAll()?;
    let (group, wallpaper, outline, props) = (
      self.group.clone(),
      self.wallpaper.clone(),
      self.outline_brush.clone(),
      self.props.clone(),
    );
    // Made in one go: one wait on the composition thread, not one per
    // visual.
    (self.strips, self.faces) =
      with_composition_thread(move |compositor, _| {
        if !is_bent {
          let face = Face::create(
            &compositor,
            &group,
            &wallpaper,
            &outline,
            &props,
          )?;
          return Ok((Vec::new(), vec![face]));
        }
        let children = group.Children()?;
        (0..STRIPS)
          .map(|index| {
            let strip = compositor.CreateContainerVisual()?;
            let clip = compositor.CreateInsetClip()?;
            props.bind_seams(
              &compositor,
              &clip.cast()?,
              SEAM,
              [index > 0, index + 1 < STRIPS],
            )?;
            strip.SetClip(&clip)?;
            #[allow(clippy::cast_precision_loss)]
            let k = (index as f32 + 0.5) / STRIPS as f32 - 0.5;
            props.bind_strip(&compositor, &strip.cast()?, k)?;
            children.InsertAtTop(&strip)?;
            let face = Face::create(
              &compositor,
              &strip,
              &wallpaper,
              &outline,
              &props,
            )?;
            Ok((strip, face))
          })
          .collect::<windows::core::Result<(Vec<_>, Vec<_>)>>()
      })?;
    self.shadow.attach(&self.group)?;

    let contents = self
      .faces
      .iter()
      .map(|face| face.content().clone())
      .collect::<Vec<_>>();
    self
      .windows
      .iter_mut()
      .try_for_each(|window| window.set_parents(&contents))
  }

  /// Sizes each strip to its slice of a card in `room`, and shifts its
  /// face so the slice shows.
  fn place_strips(&self, room: &Room) -> crate::Result<()> {
    let (width, height) = room.card;
    let strip_width = strip_width(room);
    for (index, (strip, face)) in
      self.strips.iter().zip(&self.faces).enumerate()
    {
      #[allow(clippy::cast_precision_loss)]
      let left = index as f32 * strip_width;
      strip.SetSize(size(strip_width.min(width - left), height))?;
      face.shift(left)?;
    }
    Ok(())
  }

  /// Draws it and its name, or leaves both out of drawing altogether
  /// while out of sight.
  pub fn set_shown(&self, is_shown: bool) -> crate::Result<()> {
    self.group.SetIsVisible(is_shown)?;
    self.label.SetIsVisible(is_shown)?;
    Ok(())
  }

  /// What of it moves, for a `Motion`.
  pub fn handles(&self) -> crate::Result<CardHandles> {
    Ok(CardHandles {
      props: self.props.clone(),
      card: self.group.cast()?,
      label: self.label.cast()?,
    })
  }

  /// Shows the windows of `workspace` that are on screen there, and the
  /// stacks' hidden tabs if `look` spreads them, then its minimized ones
  /// as `look` has them, over the rest; keeps the visuals of those it
  /// showed already.
  fn show_windows(
    &mut self,
    workspace: &OverviewWorkspace,
    look: &WindowLook,
    feeds: &mut Feeds,
    fonts: &mut Fonts,
    thumbnail_on: Option<HWND>,
  ) -> crate::Result<()> {
    let mut kept = std::mem::take(&mut self.windows)
      .into_iter()
      .map(|visual| (visual.hwnd(), visual))
      .collect::<HashMap<_, _>>();
    let contents = self
      .faces
      .iter()
      .map(|face| face.content().clone())
      .collect::<Vec<_>>();
    for content in &contents {
      content.Children()?.RemoveAll()?;
    }

    let minimized_look = look.of_minimized();
    let is_found_only = look
      .minimized
      .as_ref()
      .is_some_and(|minimized| minimized.is_found_only);
    let shows_tabs = look.expose.is_some_and(|look| look.shows_tabs);
    let shown = workspace
      .windows
      .iter()
      .filter(|window| {
        !window.is_minimized && (!window.is_hidden_tab || shows_tabs)
      })
      .map(|window| (window, look, false))
      .chain(minimized_look.iter().flat_map(|minimized| {
        workspace
          .windows
          .iter()
          .filter(|window| window.is_minimized && !window.is_hidden_tab)
          .map(move |window| (window, minimized, is_found_only))
      }));

    let was_found_only = std::mem::take(&mut self.found_only);
    for (window, look, is_found_only) in shown {
      // A window shown live while windows show as tiles, or the other
      // way round, is shown anew.
      let reused = kept
        .remove(&window.hwnd)
        .filter(|visual| visual.feed().tile_color() == look.tile);
      let is_new = reused.is_none();
      let mut visual = if let Some(visual) = reused {
        visual
      } else {
        let Some(feed) = feeds.get(window.hwnd, look.tile) else {
          continue;
        };
        WindowVisual::create(
          window.hwnd,
          feed,
          &self.props,
          &contents,
          // A thumbnail would show it over its stack.
          thumbnail_on.filter(|_| !window.is_hidden_tab),
        )?
      };
      visual.set_tab(window.is_hidden_tab)?;
      visual
        .set_off_desktop(window.is_minimized || window.is_hidden_tab)?;
      // Hidden until a search finds it; an open search is applied again
      // after each frame.
      if is_found_only {
        if is_new || !was_found_only.contains(&window.hwnd) {
          visual.hide()?;
        }
        self.found_only.insert(window.hwnd);
      } else if was_found_only.contains(&window.hwnd) {
        visual.set_miss(false, (0.0, 0.0))?;
      }
      visual.place(
        &self.fit.local(&window.rect),
        f32::from(window.opacity) / 255.0,
      )?;
      visual.set_borders(window.border, window.selected_border)?;
      visual.set_corner_radius(window.corner_radius)?;
      visual.attach()?;
      self.windows.push(visual);
    }

    self.spread_windows()?;
    // Last, as badges fit their windows where they are spread to.
    let titles = workspace
      .windows
      .iter()
      .map(|window| (window.hwnd, window))
      .collect::<HashMap<_, _>>();
    for visual in &mut self.windows {
      let Some(window) = titles.get(&visual.hwnd()) else {
        continue;
      };
      let look = minimized_look
        .as_ref()
        .filter(|_| window.is_minimized)
        .unwrap_or(look);
      visual.set_look(look, self.fit.scale, &window.title, fonts)?;
      visual.set_exposed(self.is_exposed && self.expose.is_some())?;
    }
    Ok(())
  }

  /// Whether a search spreads what it finds here anew: only while it
  /// finds something on a card that is spread.
  fn is_gathering(&self) -> bool {
    self.is_exposed
      && self.expose.is_some_and(|expose| expose.gathers)
      && self.hits.as_ref().is_some_and(|hits| {
        self.windows.iter().any(|w| hits.contains(&w.hwnd()))
      })
  }

  /// Works out where its windows go spread, whether they are now or not:
  /// all but those only a search shows, or those a search gathers.
  #[allow(clippy::cast_precision_loss)]
  fn spread_windows(&mut self) -> crate::Result<()> {
    let Some(expose) = self.expose else {
      return Ok(());
    };
    let is_gathering = self.is_gathering();
    let (found_only, hits) = (&self.found_only, &self.hits);
    let mut windows = self
      .windows
      .iter_mut()
      .filter(|window| {
        let hwnd = window.hwnd();
        if is_gathering {
          hits.as_ref().is_some_and(|hits| hits.contains(&hwnd))
        } else {
          !found_only.contains(&hwnd)
        }
      })
      .collect::<Vec<_>>();
    let on_screen = windows
      .iter()
      .map(|window| {
        let rect = window.rect();
        (
          rect.x() as f32,
          rect.y() as f32,
          rect.width() as f32,
          rect.height() as f32,
        )
      })
      .collect::<Vec<_>>();
    let areas = expose::arrange(&on_screen, self.size, &expose);
    for (window, area) in windows.iter_mut().zip(areas) {
      window.spread_to(self.fit.content_area(area))?;
    }
    Ok(())
  }

  /// Spreads its windows, if its look has them spread, or puts them back
  /// where they sit on the desktop.
  pub fn set_exposed(&mut self, is_exposed: bool) -> crate::Result<()> {
    if is_exposed == self.is_exposed {
      return Ok(());
    }
    self.is_exposed = is_exposed;
    self.spread_windows()?;
    let is_spread = is_exposed && self.expose.is_some();
    for window in &mut self.windows {
      window.set_exposed(is_spread)?;
    }
    self.show_misses()
  }

  /// The window the arrow key `direction` goes to from window `from`, or
  /// coming onto the card; `None` past its last, or if the keys go
  /// through cards alone.
  pub fn window_beside(
    &self,
    from: Option<isize>,
    direction: Direction,
  ) -> Option<isize> {
    let expose = self.expose?;
    if expose.arrow_keys != OverviewExposeKeys::Windows {
      return None;
    }
    let is_gathering = self.is_gathering();
    let windows = self
      .windows
      .iter()
      .filter(|window| match &self.hits {
        Some(hits) if is_gathering => hits.contains(&window.hwnd()),
        _ => !self.found_only.contains(&window.hwnd()),
      })
      .filter_map(|window| Some((window.hwnd(), window.spread()?)))
      .collect::<Vec<_>>();
    let at = from
      .and_then(|from| windows.iter().position(|(hwnd, _)| *hwnd == from));
    let areas = windows.iter().map(|(_, area)| *area).collect::<Vec<_>>();
    let index = expose::beside(&areas, at, direction)?;
    Some(windows[index].0)
  }

  /// Dims it by `shade`, from 0 to 1, as while another card is selected,
  /// outlines it if `is_outlined`, and draws window `selected`'s border as
  /// the WM does a focused window's.
  pub fn mark(
    &mut self,
    shade: f32,
    is_outlined: bool,
    selected: Option<isize>,
  ) -> crate::Result<()> {
    self.props.set_shade(shade)?;
    self.props.set_outlined(is_outlined)?;
    self.windows.iter_mut().try_for_each(|window| {
      let is_selected = selected == Some(window.hwnd());
      window.set_selected(is_selected)
    })
  }

  /// Shows its windows `matches` lacks as `search` has misses look, or
  /// brings every one back for `None`; dims it as `search` has an empty
  /// card while it holds none of them. Returns whether it is empty so.
  pub fn set_misses(
    &mut self,
    matches: Option<&HashSet<isize>>,
    search: &OverviewSearch,
    fonts: &mut Fonts,
  ) -> crate::Result<bool> {
    self.miss_look = search.miss_look();
    if self.hits.as_ref() != matches {
      self.hits = matches.cloned();
      self.spread_windows()?;
      for window in &mut self.windows {
        window.show_badge(fonts)?;
      }
    }
    self.show_misses()?;
    let is_empty = matches.is_some_and(|matches| {
      !self.windows.iter().any(|w| matches.contains(&w.hwnd()))
    });
    self.props.set_empty(if is_empty {
      search.clamped_empty_card_dim()
    } else {
      0.0
    })?;
    Ok(is_empty)
  }

  /// Fades its windows a search misses, or brings them back.
  fn show_misses(&mut self) -> crate::Result<()> {
    // The hits take the misses' places.
    let look = if self.is_gathering() {
      (1.0, 0.0)
    } else {
      self.miss_look
    };
    for window in &mut self.windows {
      let is_hit = self
        .hits
        .as_ref()
        .is_some_and(|hits| hits.contains(&window.hwnd()));
      window.set_hit(is_hit)?;
      if self.found_only.contains(&window.hwnd()) {
        // Gone without a search, faded out as one misses it.
        window.set_miss(!is_hit, (1.0, 0.0))?;
      } else {
        window.set_miss(self.hits.is_some() && !is_hit, look)?;
      }
    }
    Ok(())
  }

  /// Window `hwnd`'s rect on the card, in its own pixels (x, y, width,
  /// height), and its capture.
  pub fn window_on_card(&self, hwnd: isize) -> Option<(Area, Rc<Feed>)> {
    let window = self.windows.iter().find(|w| w.hwnd() == hwnd)?;
    let ((x, y, width, height), fit) = (window.shown_area(), &self.fit);
    Some((
      (
        fit.offset.0 + x * fit.scale,
        fit.offset.1 + y * fit.scale,
        width * fit.scale,
        height * fit.scale,
      ),
      window.feed().clone(),
    ))
  }

  /// Draws window `hwnd`'s badge again, for its icon that just arrived.
  pub fn redraw_badge(&mut self, hwnd: isize, fonts: &mut Fonts) {
    self
      .windows
      .iter_mut()
      .filter(|window| window.hwnd() == hwnd)
      .for_each(|window| window.redraw_badge(fonts));
  }

  /// Shows window `hwnd` faint while dragged off it, or whole again.
  pub fn set_lifted(
    &self,
    hwnd: isize,
    is_lifted: bool,
  ) -> crate::Result<()> {
    self
      .windows
      .iter()
      .filter(|window| window.hwnd() == hwnd)
      .try_for_each(|window| window.set_lifted(is_lifted))
  }

  /// Where `point`, in the card's own pixels, is on its workspace, in the
  /// screen coordinates its windows sit at. On a spread window, that is
  /// the same point of it where it sits on the desktop.
  #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
  pub fn workspace_point(&self, point: (f32, f32)) -> crate::Point {
    let fit = &self.fit;
    let (mut x, mut y) = fit.content_point(point);
    if let Some(window) = self.window_under(point) {
      let ((left, top, width, height), rect) =
        (window.shown_area(), window.rect());
      let part = |at: f32, from: f32, length: f32| {
        ((at - from) / length.max(1.0)).clamp(0.0, 1.0)
      };
      x = rect.x() as f32 + part(x, left, width) * rect.width() as f32;
      y = rect.y() as f32 + part(y, top, height) * rect.height() as f32;
    }
    crate::Point {
      x: fit.origin.0 + x.round() as i32,
      y: fit.origin.1 + y.round() as i32,
    }
  }

  /// The top-most window at `point`, in the card's own pixels.
  pub fn window_at(&self, point: (f32, f32)) -> Option<isize> {
    self.window_under(point).map(WindowVisual::hwnd)
  }

  fn window_under(&self, point: (f32, f32)) -> Option<&WindowVisual> {
    if self.fit.scale <= 0.0 {
      return None;
    }
    let (x, y) = self.fit.content_point(point);
    self
      .windows
      .iter()
      .rev()
      .filter(|window| !window.is_gone())
      .find(|window| {
        let (left, top, width, height) = window.shown_area();
        (left..left + width).contains(&x)
          && (top..top + height).contains(&y)
      })
  }

  /// Leans it toward the cursor, `about_x` and `about_y` degrees.
  pub fn lean_to(&self, about_x: f32, about_y: f32) -> crate::Result<()> {
    self.props.lean_to(about_x, about_y)
  }

  /// Stands it straight at once.
  pub fn unlean(&self) -> crate::Result<()> {
    self.props.unlean()
  }

  /// Moves its windows' thumbnails to where it is at `now` in `room`.
  /// Returns whether any is left.
  #[allow(clippy::cast_possible_truncation, clippy::float_cmp)]
  pub fn place_thumbnails(&mut self, now: Instant, room: &Room) -> bool {
    let pose = self.track.pose(now);
    let (width, height) = room.card;
    let (fit_scale, fit_offset) = self.fit.at(pose.real);
    let to_screen = move |x: f32, y: f32| {
      let on_card =
        (fit_offset.0 + x * fit_scale, fit_offset.1 + y * fit_scale);
      (
        pose.x + (on_card.0 - width / 2.0) * pose.scale,
        pose.y + (on_card.1 - height / 2.0) * pose.scale,
      )
    };
    // Thumbnails only move and scale: a turned, bent or lifted card hides
    // them.
    let is_flat = pose.roll == 0.0
      && pose.rot_x == 0.0
      && pose.rot_y == 0.0
      && pose.z == 0.0
      && pose.orbit == 0.0
      && pose.bend == 0.0;

    let (half_width, half_height) =
      (width * pose.scale / 2.0, height * pose.scale / 2.0);
    // The card, on the screen: DWM draws a thumbnail past its window.
    let card = RECT {
      left: (pose.x - half_width).max(0.0).round() as i32,
      top: (pose.y - half_height).max(0.0).round() as i32,
      right: (pose.x + half_width).min(room.size.0).round() as i32,
      bottom: (pose.y + half_height).min(room.size.1).round() as i32,
    };

    let mut is_left = false;
    for window in &mut self.windows {
      is_left |= window.place_thumbnail(
        is_flat.then_some(&to_screen as &dyn Fn(f32, f32) -> (f32, f32)),
        &card,
        pose.opacity,
        pose.real,
      );
    }
    is_left
  }

  /// Shows a "+" in the middle of a workspace not active yet.
  fn show_plus(
    &mut self,
    is_new: bool,
    look: &CardLook,
    fonts: &mut Fonts,
  ) -> crate::Result<()> {
    if !is_new {
      return self.faces.iter().try_for_each(|face| face.show_plus(None));
    }

    let (width, height) = look.room.card;
    let (plus_width, plus_height) =
      self.plus_text.draw(fonts, "+", height * 0.3, look.text);
    #[allow(clippy::cast_precision_loss)]
    let plus_size = (plus_width as f32, plus_height as f32);
    let offset = Vector3 {
      X: (width - plus_size.0) / 2.0,
      Y: (height - plus_size.1) / 2.0,
      Z: 0.0,
    };
    let brush = self.plus_text.painting().brush();
    self.faces.iter().try_for_each(|face| {
      face.show_plus(Some((brush, plus_size, offset)))
    })
  }
}

impl Drop for Card {
  fn drop(&mut self) {
    self.windows.clear();
    self.faces.clear();
    let (cards, labels) = &self.layers;
    if let Ok(children) = cards.Children() {
      let _ = children.Remove(&self.group);
    }
    if let Ok(children) = labels.Children() {
      let _ = children.Remove(&self.label);
    }
  }
}

/// How a workspace's content maps onto its card: the content area (wider
/// than the working area for a scrolling workspace's strip) shrunk to fit
/// the card and centered on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ContentFit {
  /// Top-left of the content, in screen coordinates.
  origin: (i32, i32),
  scale: f32,
  /// Where the content's top-left lands on the card.
  offset: (f32, f32),
  /// Where it lands at full size, as on the real screen: off the card for
  /// a strip reaching past its monitor.
  real_offset: (f32, f32),
}

impl ContentFit {
  #[allow(clippy::cast_precision_loss)]
  fn new(work: &Rect, content: &Rect) -> Self {
    let content = content.union(work);
    let (card_width, card_height) =
      (work.width() as f32, work.height() as f32);
    let (content_width, content_height) = (
      content.width().max(1) as f32,
      content.height().max(1) as f32,
    );
    let scale = (card_width / content_width)
      .min(card_height / content_height)
      .min(1.0);

    Self {
      origin: (content.x(), content.y()),
      scale,
      offset: (
        (card_width - content_width * scale) / 2.0,
        (card_height - content_height * scale) / 2.0,
      ),
      real_offset: (
        (content.x() - work.x()) as f32,
        (content.y() - work.y()) as f32,
      ),
    }
  }

  /// Its scale and offset `real` of the way from fitted to the card to as
  /// on the real screen; as `CONTENT_FIT` has them.
  #[allow(clippy::cast_precision_loss)]
  fn at(&self, real: f32) -> (f32, (f32, f32)) {
    let lerp = |a: f32, b: f32| a + (b - a) * real;
    (
      lerp(self.scale, 1.0),
      (
        lerp(self.offset.0, self.real_offset.0),
        lerp(self.offset.1, self.real_offset.1),
      ),
    )
  }

  /// `point`, in the card's own pixels, in the content's.
  fn content_point(&self, point: (f32, f32)) -> (f32, f32) {
    let scale = self.scale.max(0.01);
    (
      (point.0 - self.offset.0) / scale,
      (point.1 - self.offset.1) / scale,
    )
  }

  /// `area`, in the card's own pixels, in the content's.
  fn content_area(&self, (x, y, width, height): Area) -> Area {
    let (x, y) = self.content_point((x, y));
    let scale = self.scale.max(0.01);
    (x, y, width / scale, height / scale)
  }

  /// `rect`, in screen coordinates, in the content's own pixels.
  fn local(&self, rect: &Rect) -> Rect {
    Rect::from_xy(
      rect.x() - self.origin.0,
      rect.y() - self.origin.1,
      rect.width(),
      rect.height(),
    )
  }
}

#[cfg(test)]
mod tests {
  use super::ContentFit;
  use crate::Rect;

  #[test]
  fn a_workspace_on_its_area_fits_as_it_is() {
    let work = Rect::from_xy(0, 48, 2560, 1392);
    let fit = ContentFit::new(&work, &work);
    assert!((fit.scale - 1.0).abs() < f32::EPSILON);
    assert_eq!(fit.offset, (0.0, 0.0));
    assert_eq!(
      fit.local(&Rect::from_xy(10, 58, 100, 100)),
      Rect::from_xy(10, 10, 100, 100)
    );
  }

  #[test]
  fn a_wide_strip_shrinks_to_fit_and_centers() {
    let work = Rect::from_xy(0, 0, 2000, 1000);
    let strip = Rect::from_xy(-1000, 0, 4000, 1000);
    let fit = ContentFit::new(&work, &strip);
    assert!((fit.scale - 0.5).abs() < f32::EPSILON);
    assert_eq!(fit.offset, (0.0, 250.0));
    assert_eq!(fit.origin, (-1000, 0));
    // At full size, the strip's part left of the monitor is off the card.
    assert_eq!(fit.at(1.0), (1.0, (-1000.0, 0.0)));
    assert_eq!(fit.at(0.0), (0.5, (0.0, 250.0)));
    // The whole card holds the strip, and room above and below it.
    assert_eq!(
      fit.content_area((0.0, 0.0, 2000.0, 1000.0)),
      (0.0, -500.0, 4000.0, 2000.0)
    );
  }
}
