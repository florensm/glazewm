//! What the overview shows over and around its cards and windows: the
//! highlights, the picked window's tag and the workspaces' names.

use std::time::Instant;

use windows::Win32::Foundation::HWND;

use super::{
  card_tilt,
  scenes::{scene_window_shown, SHELF_LABEL},
  to_f32_size, PlaceContext, Screen,
};
use crate::{
  overview::{
    chrome::{
      card_radius, close_size, draw_close, draw_label, draw_note,
      draw_tag, label_size, note_size, tag_size, with_alpha, ClosePicture,
      LabelPicture, SliceLook, TagPicture, CLOSE_BUTTON,
    },
    glide::GlideRect,
    layout::{grid_name_place, CardMetrics, RectF, LABEL_GAP},
    overlays::{Highlight, Tag},
    state::{Mode, Toward},
    thumbnail::Thumbnail,
    thumbnails::Picture,
  },
  OverviewLayout, OverviewLayoutMode, OverviewStackDirection,
  OverviewStackNames, OverviewStyle, OverviewWindowHighlightStyle,
  OverviewWorkspaces,
};

/// Corner radius a workspace's highlight is drawn with, and its gap to
/// what it highlights, in logical pixels.
pub(super) const RING_RADIUS: f32 = 16.0;
const RING_GAP: f32 = 5.0;

/// How far the glow on a hovered card reaches, in logical pixels.
const HOVER_GLOW_REACH: f32 = 10.0;

/// Corner radius a window's highlight is drawn with, in logical pixels.
const WINDOW_RING_RADIUS: f32 = 10.0;

/// Corner radius of a window shown in the overview, which the selected
/// window's ring or glow stays concentric with, in logical pixels.
const WINDOW_CORNER_RADIUS: f32 = 5.0;

/// Corner radius of the ring around the screen with the keyboard, and its
/// gap to the screen's edges, in logical pixels.
const SCREEN_RING_RADIUS: f32 = 14.0;
const SCREEN_RING_GAP: f32 = 6.0;

/// A workspace's name beside its card, for cards without a header.
pub(super) struct Label {
  pub(super) picture: Picture,
  pub(super) drawn: Option<LabelPicture>,
}

/// What the overview shows over and around its cards and windows.
pub(super) struct Overlays {
  /// Around the screen with the keyboard, when there are several.
  pub(super) screen_ring: Highlight<()>,

  /// Around the selected workspace, or the one a window would drop on.
  pub(super) workspace_ring: Highlight<usize>,

  /// Around the workspace under the cursor.
  pub(super) hover_ring: Highlight<usize>,

  /// Around the picked window.
  pub(super) window_ring: Highlight<isize>,

  /// Around the half of a window a dragged window would land in.
  pub(super) drop_ring: Highlight<(isize, Toward)>,

  /// The picked window's title, under it.
  pub(super) tag: Tag<TagPicture>,

  /// A button closing the picked window, on its top-right corner.
  pub(super) close: Tag<ClosePicture>,

  /// Where the shown workspace has no windows.
  pub(super) note: Tag<String>,

  /// Over the exposé's shelf, while it has windows.
  pub(super) shelf_label: Tag<String>,

  /// The shown workspace's working area as the activities' scene lays it
  /// out, which its note centers on.
  pub(super) workspace_rect: GlideRect,

  /// A name per workspace.
  pub(super) labels: Vec<Label>,
}

impl Overlays {
  /// Overlays whose highlights and tags settle over `highlight_ms`; the
  /// shown workspace's area moves at the pace it is sent with.
  pub(super) fn new(highlight_ms: f32) -> Option<Self> {
    Some(Self {
      screen_ring: Highlight::new(highlight_ms)?,
      workspace_ring: Highlight::new(highlight_ms)?,
      hover_ring: Highlight::new(highlight_ms)?,
      window_ring: Highlight::new(highlight_ms)?,
      drop_ring: Highlight::new(highlight_ms)?,
      tag: Tag::new(highlight_ms)?,
      close: Tag::new(highlight_ms)?,
      note: Tag::new(highlight_ms)?,
      shelf_label: Tag::new(highlight_ms)?,
      workspace_rect: GlideRect::new(RectF::default()),
      labels: Vec::new(),
    })
  }

  /// Settles the highlights and tags over `highlight_ms` from now on.
  pub(super) fn retune(&mut self, highlight_ms: f32) {
    self.screen_ring.mark.retune(highlight_ms);
    self.workspace_ring.mark.retune(highlight_ms);
    self.hover_ring.mark.retune(highlight_ms);
    self.window_ring.mark.retune(highlight_ms);
    self.drop_ring.mark.retune(highlight_ms);
    self.tag.mark.retune(highlight_ms);
    self.close.mark.retune(highlight_ms);
    self.note.mark.retune(highlight_ms);
    self.shelf_label.mark.retune(highlight_ms);
  }

  /// Registers what `layout` shows of them on `host`, bottom to top.
  pub(super) fn register(
    &mut self,
    host: HWND,
    layout: OverviewLayoutMode,
  ) {
    for label in &mut self.labels {
      label.picture.register(host);
    }

    self.screen_ring.slices.register(host);
    self.hover_ring.slices.register(host);
    self.workspace_ring.slices.register(host);
    self.window_ring.slices.register(host);
    self.drop_ring.slices.register(host);
    self.tag.picture.register(host);
    self.close.picture.register(host);

    if layout.has_scene() {
      self.note.picture.register(host);
      self.shelf_label.picture.register(host);
    }
  }

  /// Hands their thumbnails over to `retired`, still registered.
  pub(super) fn retire(&mut self, retired: &mut Vec<Thumbnail>) {
    for label in &mut self.labels {
      label.picture.retire(retired);
    }
    for slices in [
      &mut self.screen_ring.slices,
      &mut self.hover_ring.slices,
      &mut self.workspace_ring.slices,
      &mut self.window_ring.slices,
      &mut self.drop_ring.slices,
    ] {
      slices.retire(retired);
    }
    self.tag.picture.retire(retired);
    self.close.picture.retire(retired);
    self.note.picture.retire(retired);
    self.shelf_label.picture.retire(retired);
  }

  /// Draws the highlights in `style`, at `metrics`' scale; each only if
  /// its look changed.
  #[allow(clippy::cast_possible_truncation)]
  fn draw_looks(&mut self, style: &OverviewStyle, metrics: &CardMetrics) {
    let px = |length: f32| (length * metrics.scale_factor).round() as i32;
    let accent = style.accent;
    self.screen_ring.slices.draw(SliceLook::ring(
      px(SCREEN_RING_RADIUS),
      px(3.0).max(1),
      with_alpha(accent, 0.7),
    ));
    self.workspace_ring.slices.draw(SliceLook::ring(
      px(RING_RADIUS),
      px(3.0).max(1),
      accent,
    ));
    // A soft glow rather than a second, fainter ring, so a hovered card
    // can't pass for the selected one.
    self.hover_ring.slices.draw(SliceLook::glow(
      px(RING_RADIUS),
      px(HOVER_GLOW_REACH),
      with_alpha(accent, 0.4),
    ));
    let highlight = style.window_highlight;
    let radius = px(WINDOW_CORNER_RADIUS + highlight.gap.max(0.0));
    let width = px(highlight.width).max(1);
    match highlight.style {
      OverviewWindowHighlightStyle::Ring => {
        self
          .window_ring
          .slices
          .draw(SliceLook::ring(radius, width, accent));
      }
      OverviewWindowHighlightStyle::Glow => {
        self.window_ring.slices.draw(SliceLook::glow(
          radius,
          width,
          with_alpha(accent, 0.55),
        ));
      }
      OverviewWindowHighlightStyle::None => {}
    }
    self.drop_ring.slices.draw(SliceLook::ring(
      px(WINDOW_RING_RADIUS),
      px(3.0).max(1),
      accent,
    ));
  }

  /// Hides every highlight at once, e.g. for a new open.
  pub(super) fn reset(&mut self) {
    self.screen_ring.mark.reset();
    self.workspace_ring.mark.reset();
    self.hover_ring.mark.reset();
    self.window_ring.mark.reset();
    self.drop_ring.mark.reset();
    self.tag.mark.reset();
    self.close.mark.reset();
    self.note.mark.reset();
    self.shelf_label.mark.reset();
  }

  /// Forgets what the pictures show, so they are all drawn anew.
  pub(super) fn forget_drawn(&mut self) {
    self.tag.drawn = None;
    self.close.drawn = None;
    self.note.drawn = None;
    self.shelf_label.drawn = None;
    for label in &mut self.labels {
      label.drawn = None;
    }
  }

  /// Advances their fades by `dt` seconds. Returns whether any still
  /// moves.
  pub(super) fn step(&mut self, dt: f32) -> bool {
    [
      self.screen_ring.mark.step(dt),
      self.workspace_ring.mark.step(dt),
      self.hover_ring.mark.step(dt),
      self.window_ring.mark.step(dt),
      self.drop_ring.mark.step(dt),
      self.tag.mark.step(dt),
      self.close.mark.step(dt),
      self.note.mark.step(dt),
      self.shelf_label.mark.step(dt),
      self.workspace_rect.step(dt),
    ]
    .contains(&true)
  }
}

impl Screen {
  /// Keeps a label picture per workspace.
  pub(super) fn ensure_labels(&mut self) {
    let count = self.workspaces().len();
    let Some(overlays) = &mut self.overlays else {
      return;
    };

    while overlays.labels.len() < count {
      let Some(picture) = Picture::new() else {
        break;
      };
      overlays.labels.push(Label {
        picture,
        drawn: None,
      });
    }
    overlays.labels.truncate(count);
  }

  /// Redraws the highlights, labels and tags whose content changed, or all
  /// of them when `force`.
  pub(super) fn refresh_overlays(
    &mut self,
    style: &OverviewStyle,
    force: bool,
  ) {
    let metrics = self.metrics;
    let scale_factor = metrics.scale_factor;
    let notify = self.notify;

    let labels = self.label_pictures();
    let tag = self.tag_picture();
    let note = self.note_text();
    let shelf_text =
      self.shelf_band().map_or(SHELF_LABEL, |(_, text)| text);
    let max_tag = (560.0 * scale_factor).min(metrics.view.0 * 0.6);

    let Some(overlays) = &mut self.overlays else {
      return;
    };
    if force {
      overlays.forget_drawn();
    }

    overlays.draw_looks(style, &metrics);

    for (label, picture) in overlays.labels.iter_mut().zip(labels) {
      if label.drawn.as_ref() != Some(&picture) {
        let size = label_size(&picture, style, scale_factor);
        label.picture.draw(size, |surface| {
          draw_label(surface, &picture, style, scale_factor);
        });
        label.drawn = Some(picture);
      }
    }

    if let Some(tag) = tag {
      if overlays.tag.drawn.as_ref() != Some(&tag) {
        let size = tag_size(&tag, style, scale_factor, max_tag);
        overlays.tag.picture.draw(size, |surface| {
          draw_tag(surface, &tag, style, scale_factor, notify);
        });
        overlays.tag.drawn = Some(tag);
      }
    }

    let close = ClosePicture::new(style);
    if overlays.close.drawn != Some(close) {
      overlays
        .close
        .picture
        .draw(close_size(scale_factor), |surface| {
          draw_close(surface, close, scale_factor);
        });
      overlays.close.drawn = Some(close);
    }

    if let Some(note) = note {
      if overlays.note.drawn.as_ref() != Some(&note) {
        let size = note_size(&note, style, scale_factor);
        overlays.note.picture.draw(size, |surface| {
          draw_note(surface, &note, style, scale_factor);
        });
        overlays.note.drawn = Some(note);
      }
    }

    // Drawn ahead, so it's ready whenever a shelf comes.
    let shelf_label = shelf_text.to_string();
    if overlays.shelf_label.drawn.as_ref() != Some(&shelf_label) {
      let size = note_size(&shelf_label, style, scale_factor);
      overlays.shelf_label.picture.draw(size, |surface| {
        draw_note(surface, &shelf_label, style, scale_factor);
      });
      overlays.shelf_label.drawn = Some(shelf_label);
    }
  }

  /// Where the close button shows for `picked`, the picked window and
  /// where it shows: over its top-right corner, in the large view only,
  /// and not while a window is dragged.
  fn close_rect(
    &self,
    picked: Option<(isize, RectF)>,
    view: &RectF,
  ) -> Option<(isize, RectF, f32)> {
    if !self.focus.layout.has_scene() || self.focus.is_dragging {
      return None;
    }
    let (hwnd, rect) = picked?;
    let size = self.metrics.px(CLOSE_BUTTON);
    let x = (rect.right() - size * 0.7).min(view.right() - size);
    let y = (rect.y - size * 0.3).max(view.y);
    Some((hwnd, RectF::new(x, y, size, size), 1.0))
  }

  /// The window whose close button is under (`x`, `y`), once it shows
  /// clearly.
  pub(super) fn hit_close(&self, x: f32, y: f32) -> Option<isize> {
    if self.zoom.is_some() {
      return None;
    }
    let (_, hwnd) = self.picked_window()?;
    let (rect, _, alpha) = self.overlays.as_ref()?.close.mark.shown()?;
    (alpha > 0.5 && rect.contains(x, y)).then_some(hwnd)
  }

  /// Each workspace's name beside its card.
  pub(super) fn label_pictures(&self) -> Vec<LabelPicture> {
    self
      .workspaces()
      .iter()
      .map(|workspace| LabelPicture {
        text: workspace.label.clone(),
        is_displayed: workspace.is_displayed,
        is_special: workspace.is_special,
      })
      .collect()
  }

  /// The window marked as picked, and its card: during a search, the
  /// match its list is on, wherever the selection is; else the selected
  /// window.
  pub(super) fn picked_window(&self) -> Option<(usize, isize)> {
    let focus = &self.focus;
    if !focus.query.is_empty() {
      return focus.search_current;
    }
    focus
      .selected_window
      .filter(|_| focus.mode == Mode::Windows)
      .map(|hwnd| (focus.selected, hwnd))
  }

  /// The tag under the picked window, where windows aren't captioned on
  /// cards.
  pub(super) fn tag_picture(&self) -> Option<TagPicture> {
    if !self.focus.layout.has_scene() {
      return None;
    }

    let (index, hwnd) = self.picked_window()?;
    let window = self
      .workspaces()
      .get(index)?
      .windows
      .iter()
      .find(|window| window.hwnd == hwnd)?;

    Some(TagPicture {
      hwnd,
      text: window.display_title(),
      icons: self.icons,
    })
  }

  /// Band the shown workspace's shelf takes, while it has windows on
  /// one: the one a search gathers matches in, while it does.
  pub(super) fn shelf_band(&self) -> Option<(RectF, &'static str)> {
    if !self.focus.layout.has_scene() {
      return None;
    }
    let shown = self.gathering_in().unwrap_or(self.focus.selected);
    self.scenes.get(shown)?.shelf
  }

  /// What shows where the shown workspace has no windows.
  pub(super) fn note_text(&self) -> Option<String> {
    // A search's matches gathered from elsewhere fill it.
    if !self.focus.layout.has_scene() || self.gather_home.is_some() {
      return None;
    }

    let index = self.focus.selected;
    let workspace = self.workspaces().get(index)?;
    let is_empty = self
      .scenes
      .get(index)
      .is_none_or(|scene| scene.windows.is_empty());

    is_empty.then(|| {
      if workspace.is_new {
        "New workspace"
      } else if workspace.is_special {
        "Drop windows here"
      } else {
        "No windows"
      }
      .to_string()
    })
  }

  /// Where workspace `index` shows now in the layout: its card or its
  /// miniature, with how much its corners are scaled from a highlight's.
  pub(super) fn workspace_rect(
    &self,
    index: usize,
    context: &PlaceContext,
  ) -> Option<(RectF, f32)> {
    let gap = self.metrics.px(RING_GAP);

    let card = self.cards.get(index)?;
    let rect = context.camera.apply(&card.placement().rect(&card.metrics));
    let scale = rect.w / card.metrics.width.max(1.0);
    let corner = self.style().map_or(0.0, |style| style.corner_radius);
    let radius = card_radius(&card.metrics, corner) * scale + gap;

    Some((rect.inset(-gap), radius / self.metrics.px(RING_RADIUS)))
  }

  /// Where window `hwnd` of workspace `index` shows now: in the scene for
  /// the activities' shown workspace, or else on its card.
  pub(super) fn window_rect_in(
    &self,
    index: usize,
    hwnd: isize,
    context: &PlaceContext,
  ) -> Option<RectF> {
    // In the scene for the shown workspace, or for a window a search
    // gathered from another.
    let shown = self.scenes.get(index).and_then(|scene| {
      scene.windows.iter().find(|window| {
        // Not a stack's other tab, outside the exposé.
        window.preview.hwnd == hwnd && window.alpha_target() > 0.0
      })
    });
    if self.focus.layout.has_scene()
      && (index == self.focus.selected || shown.is_some())
    {
      let window = shown?;
      let landing =
        (self.closing_card() == Some(index)).then_some(context.fade);
      let (rect, _) = scene_window_shown(window, landing);
      return Some(context.camera.apply(&rect));
    }

    let card = self.cards.get(index)?;
    let preview =
      card.previews.iter().find(|preview| preview.hwnd == hwnd)?;
    Some(
      context
        .camera
        .apply(&card.placement().map(&card.metrics, &preview.tile.rect)),
    )
  }

  /// Workspace the selection's ring is around: where a window would drop
  /// (on what it is dragged over, or where it is carried to), or else the
  /// selection, on the screen with the keyboard.
  pub(super) fn ringed(&self) -> Option<usize> {
    let focus = &self.focus;
    if focus.is_dragging || !focus.is_active {
      focus.drop
    } else {
      focus.drop.or(Some(focus.selected))
    }
  }

  /// Moves the highlights onto what they mark now and places them,
  /// with the labels and tags. Returns whether any is still settling.
  #[allow(clippy::too_many_lines)]
  pub(super) fn place_overlays(&mut self, context: &PlaceContext) -> bool {
    let now = Instant::now();
    let focus = &self.focus;
    let layout = focus.layout;
    let selected = focus.selected;
    let view = context.view;
    let chrome = context.chrome;
    let px = |length: f32| length * self.metrics.scale_factor;

    let ringed = self.ringed();
    let ring_target = ringed.and_then(|index| {
      self
        .workspace_rect(index, context)
        .map(|(rect, scale)| (index, rect, scale))
    });

    let hover_target = focus
      .hover
      .filter(|hovered| {
        *hovered != selected
          && Some(*hovered) != ringed
          && !focus.is_dragging
      })
      .and_then(|index| {
        // The glow's picture starts its fade its reach out from the rect,
        // which then starts at the card.
        let grow = px(HOVER_GLOW_REACH - RING_GAP);
        self
          .workspace_rect(index, context)
          .map(|(rect, scale)| (index, rect.inset(-grow), scale))
      });

    let picked_rect = self.picked_window().and_then(|(index, hwnd)| {
      self
        .window_rect_in(index, hwnd, context)
        .map(|rect| (hwnd, rect))
    });
    let highlight = self.style().map(|style| style.window_highlight);
    let window_target =
      picked_rect
        .zip(highlight)
        .and_then(|((hwnd, rect), highlight)| {
          let outset = match highlight.style {
            OverviewWindowHighlightStyle::Ring => highlight.gap,
            // The glow's picture starts its fade `width` out from the
            // rect.
            OverviewWindowHighlightStyle::Glow => {
              highlight.gap + highlight.width
            }
            OverviewWindowHighlightStyle::None => return None,
          };
          Some((hwnd, rect.inset(-px(outset.max(0.0))), 1.0))
        });

    // The half of the window a dragged window would land beside.
    let drop_target = focus.drop.zip(focus.drop_beside).and_then(
      |(index, (hwnd, side))| {
        let rect = self.window_rect_in(index, hwnd, context)?;
        Some(((hwnd, side), half(&rect, side).inset(px(2.0)), 1.0))
      },
    );

    let tag_target = picked_rect
      .filter(|_| layout.has_scene())
      .zip(self.overlays.as_ref())
      .map(|((hwnd, rect), overlays)| {
        let (width, height) = to_f32_size(overlays.tag.picture.size());
        let x = (rect.x + rect.w / 2.0 - width / 2.0)
          .clamp(px(8.0), (view.w - width - px(8.0)).max(px(8.0)));
        // Under the window, or else over its bottom edge.
        let below = rect.bottom() + px(8.0);
        let y = if below + height <= self.search_y.target - px(4.0) {
          below
        } else if rect.h > height * 2.0 {
          rect.bottom() - height - px(10.0)
        } else {
          rect.y - px(8.0) - height
        };
        (hwnd, RectF::new(x, y, width, height), 1.0)
      });

    let close_target = self.close_rect(picked_rect, &view);

    let note_target =
      self
        .note_text()
        .zip(self.overlays.as_ref())
        .map(|(_, overlays)| {
          let (width, height) = to_f32_size(overlays.note.picture.size());
          let (cx, cy) = overlays.workspace_rect.value().center();
          #[allow(clippy::cast_possible_wrap)]
          let key = selected as isize;
          (
            key,
            RectF::new(cx - width / 2.0, cy - height / 2.0, width, height),
            1.0,
          )
        });

    // Centered over the shelf, at the top of its band.
    let shelf_target = self.shelf_band().zip(self.overlays.as_ref()).map(
      |((band, _), overlays)| {
        let (width, height) =
          to_f32_size(overlays.shelf_label.picture.size());
        let cx = band.center().0;
        #[allow(clippy::cast_possible_wrap)]
        let key = selected as isize;
        (
          key,
          RectF::new(cx - width / 2.0, band.y, width, height),
          1.0,
        )
      },
    );

    let screen_target = focus
      .marks_keyboard
      .then(|| ((), view.inset(px(SCREEN_RING_GAP)), 1.0));

    let label_rects = self.label_rects(context);
    // The hovered card's glow turns with it as it leans.
    let hover_tilt = hover_target.and_then(|(index, rect, _)| {
      let card = self.cards.get(index)?;
      card_tilt(card, &rect, context.lean_degrees, &view)
    });

    let Some(overlays) = &mut self.overlays else {
      return false;
    };
    let mut is_gliding = false;

    // Each shows on what it marks next rather than travelling over to
    // it, which with several rings on the move looks restless.
    is_gliding |= overlays.screen_ring.mark.follow(screen_target, now);
    overlays.screen_ring.place(&view, chrome);
    is_gliding |= overlays.workspace_ring.mark.follow(ring_target, now);
    overlays.workspace_ring.place(&view, chrome);
    is_gliding |= overlays.hover_ring.mark.follow(hover_target, now);
    overlays.hover_ring.slices.set_tilt(hover_tilt);
    overlays.hover_ring.place(&view, chrome);
    is_gliding |= overlays.window_ring.mark.follow(window_target, now);
    overlays.window_ring.place(&view, chrome);
    is_gliding |= overlays.drop_ring.mark.follow(drop_target, now);
    overlays.drop_ring.place(&view, chrome);

    for (label, rect) in overlays.labels.iter_mut().zip(&label_rects) {
      if let Some((rect, opacity)) = rect {
        label.picture.place(rect, &view, *opacity);
      } else {
        label.picture.hide();
      }
    }

    is_gliding |= overlays.tag.mark.follow(tag_target, now);
    overlays.tag.place(&view, chrome);
    is_gliding |= overlays.close.mark.follow(close_target, now);
    overlays.close.place(&view, chrome);
    is_gliding |= overlays.note.mark.follow(note_target, now);
    overlays.note.place(&view, chrome);
    is_gliding |= overlays.shelf_label.mark.follow(shelf_target, now);
    overlays.shelf_label.place(&view, chrome);

    is_gliding
  }

  /// Where each workspace's name shows now, and how strongly: under its
  /// miniature in the activities, and beside its card in the stack.
  pub(super) fn label_rects(
    &self,
    context: &PlaceContext,
  ) -> Vec<Option<(RectF, f32)>> {
    let layout = self.focus.layout;
    let gap = self.metrics.px(LABEL_GAP);
    let view = context.view;
    let stack_names = stack_name_place(&layout.layout);
    let Some(overlays) = &self.overlays else {
      return Vec::new();
    };

    self
      .cards
      .iter()
      .zip(&overlays.labels)
      .enumerate()
      .map(|(index, (card, label))| {
        let is_stack = layout.is_list();
        // No names without their row.
        if !is_stack
          && (!layout.has_scene() || !self.scene_chrome().has_row())
        {
          return None;
        }
        let rect =
          context.camera.apply(&card.placement().rect(&card.metrics));
        let (width, height) = to_f32_size(label.picture.size());
        // Centered across a card, kept on screen however far its strip
        // reaches.
        let across = (rect.x + rect.w / 2.0 - width / 2.0)
          .clamp(gap, (view.w - width - gap).max(gap));
        let (x, y) = match (is_stack, stack_names) {
          (false, _) => {
            (rect.x + rect.w / 2.0 - width / 2.0, rect.bottom() + gap)
          }
          (true, OverviewStackNames::Beside) => {
            (rect.x - gap - width, rect.y + rect.h / 2.0 - height / 2.0)
          }
          (true, OverviewStackNames::Above) => {
            (across, rect.y - gap - height)
          }
          (true, OverviewStackNames::Below) => {
            (across, rect.bottom() + gap)
          }
          (true, OverviewStackNames::Hidden) => return None,
        };

        // In with its card as it pops in.
        let appear =
          context.entrance.map_or(1.0, |(entrance, elapsed)| {
            entrance.appear(index, elapsed).0
          });
        Some((
          RectF::new(x, y, width, height),
          context.chrome
            * card.alpha.value()
            * card.arrival.value
            * appear,
        ))
      })
      .collect()
  }
}

/// Where a list shows its names: `beside` a card is above it in a
/// horizontal list, where its neighbour is beside it, and below it in a
/// grid.
fn stack_name_place(layout: &OverviewLayout) -> OverviewStackNames {
  if layout.workspaces == OverviewWorkspaces::Grid {
    return grid_name_place(layout);
  }
  match (layout.workspace_names, layout.workspaces.direction()) {
    (OverviewStackNames::Beside, OverviewStackDirection::Horizontal) => {
      OverviewStackNames::Above
    }
    (names, _) => names,
  }
}

/// The half of `rect` on `side`.
fn half(rect: &RectF, side: Toward) -> RectF {
  let (w, h) = (rect.w / 2.0, rect.h / 2.0);
  match side {
    Toward::Left => RectF::new(rect.x, rect.y, w, rect.h),
    Toward::Right => RectF::new(rect.x + w, rect.y, w, rect.h),
    Toward::Up => RectF::new(rect.x, rect.y, rect.w, h),
    Toward::Down => RectF::new(rect.x, rect.y + h, rect.w, h),
  }
}
