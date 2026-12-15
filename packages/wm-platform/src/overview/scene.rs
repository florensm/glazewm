//! Windows of the workspaces shown on their own rather than on a card,
//! laid out or spread.
//! Each has a preview and springs of its own, so it can fly between where
//! it is on screen and where the layout puts it.

use crate::{
  overview::{
    glide::{Glide, GlideRect},
    layout::{RectF, Spring, Tile},
    thumbnails::{Preview, Stacking},
  },
  OverviewOnScreen, OverviewPace, OverviewSpringPace, OverviewWindow,
  OverviewWorkspace,
};

/// How much larger a window grows for a moment as it sets off after
/// holding still, as a fraction of its size: a pop marking its turn.
const POP_LIFT: f32 = 0.06;

/// A window on a scene.
///
/// It moves at the pace of whatever sent it moving, e.g. a search's or a
/// switch's, given with each move.
pub(crate) struct SceneWindow {
  pub preview: Preview,
  rect: GlideRect,
  alpha: Glide,

  /// How much larger than its rect it shows, as a fraction of its size,
  /// e.g. while it matches a search.
  lift: Glide,

  /// A tab of a stack other than its shown one: only spread windows show
  /// it.
  pub is_hidden_tab: bool,

  /// Minimized: shown as a placeholder, among spread windows or on a
  /// shelf.
  pub is_minimized: bool,

  /// Seconds it still holds still before it moves, e.g. flying out after
  /// the windows nearer the focused one, and the pace it pops at then.
  hold: Option<(f32, OverviewSpringPace)>,

  /// How far it has faded in since its thumbnails were registered, which
  /// an open does for windows but the shown workspace's over its first
  /// frames.
  arrival: Spring,
}

impl SceneWindow {
  /// Starts out invisible where it is on screen, on a scene whose
  /// coordinates start at screen point `origin`.
  pub(crate) fn new(preview: Preview, origin: (f32, f32)) -> Self {
    let start = preview.screen_rect.translate(-origin.0, -origin.1);
    Self {
      preview,
      rect: GlideRect::new(start),
      alpha: Glide::steady(0.0, 0.002),
      lift: Glide::steady(0.0, 0.0005),
      is_hidden_tab: false,
      is_minimized: false,
      hold: None,
      arrival: Spring::new(1.0, 0.0, 0.002),
    }
  }

  /// Where it is now.
  pub fn rect(&self) -> RectF {
    self.rect.value()
  }

  /// Where it heads.
  pub fn target(&self) -> RectF {
    self.rect.target()
  }

  /// How strongly it shows now.
  pub fn alpha(&self) -> f32 {
    self.alpha.value()
  }

  /// How far it has faded in since its thumbnails were registered, which
  /// its placement takes on top of `alpha`.
  pub fn arrival(&self) -> f32 {
    self.arrival.value
  }

  /// Fades it in over `settle_ms` from unseen, as its thumbnails were
  /// just registered.
  pub fn arrive(&mut self, settle_ms: f32) {
    self.arrival.retune(settle_ms);
    self.arrival.snap(0.0);
    self.arrival.target = 1.0;
  }

  /// How strongly it shows once settled.
  pub fn alpha_target(&self) -> f32 {
    self.alpha.target()
  }

  /// How much larger than its rect it shows now.
  pub fn lift(&self) -> f32 {
    self.lift.value()
  }

  /// Sends it to `rect` and `alpha` at `pace`; there at once if `snap`.
  pub fn retarget(
    &mut self,
    rect: &RectF,
    alpha: f32,
    pace: &OverviewPace,
    snap: bool,
  ) {
    self.rect.aim(rect, pace, snap);
    self.alpha.aim(alpha, pace, snap);
  }

  /// Grows it by `lift` at `pace`.
  pub fn lift_to(&mut self, lift: f32, pace: &OverviewPace) {
    self.lift.aim(lift, pace, false);
  }

  /// Fades it to `alpha` at `pace` where it is, stopped there rather than
  /// drifting on.
  pub fn fade_in_place(
    &mut self,
    alpha: f32,
    pace: &OverviewPace,
    snap: bool,
  ) {
    self.rect.hold();
    self.alpha.aim(alpha, pace, snap);
  }

  /// Shows it at `rect` at full strength at once, heading on at `pace` to
  /// where it headed, and staying shown, e.g. flying out of its card.
  ///
  /// Shown for good, not just for now: a scene being zoomed into holds
  /// still and isn't retargeted, so a window left fading out would fade
  /// away mid-zoom.
  pub fn show_from(&mut self, rect: &RectF, pace: &OverviewPace) {
    let target = self.target();
    self.rect.aim(rect, pace, true);
    self.rect.aim(&target, pace, false);
    self.alpha.snap(1.0);
  }

  /// Starts it out unseen at `rect`, heading on at `pace` to where it
  /// headed and fading in on the way, e.g. sliding in from the side.
  pub fn appear_from(&mut self, rect: &RectF, pace: &OverviewPace) {
    let target = self.target();
    self.rect.aim(rect, pace, true);
    self.rect.aim(&target, pace, false);
    let alpha = self.alpha.target();
    self.alpha.snap(0.0);
    self.alpha.aim(alpha, pace, false);
  }

  /// Knocks it about `dx` and `dy` off where it heads, from where it
  /// springs back at `pace`.
  pub fn kick(&mut self, dx: f32, dy: f32, pace: OverviewSpringPace) {
    self.rect.kick(dx, dy, pace);
  }

  /// Holds still for `seconds` before it moves on, popping as it does at
  /// `pace`.
  pub fn hold_for(&mut self, seconds: f32, pace: OverviewSpringPace) {
    // Above 0 however short, so even the first to go pops.
    self.hold = Some((seconds.max(f32::EPSILON), pace));
  }

  /// Advances by `dt` seconds. Returns whether it is still moving.
  pub fn step(&mut self, dt: f32) -> bool {
    if let Some((seconds, pace)) = self.hold {
      let left = seconds - dt;
      if left > 0.0 {
        self.hold = Some((left, pace));
        return true;
      }
      self.hold = None;
      self.lift.push(POP_LIFT, pace);
    }
    self.rect.step(dt)
      | self.alpha.step(dt)
      | self.lift.step(dt)
      | self.arrival.step(dt)
  }
}

/// A workspace's windows laid out on their own, bottom to top.
#[derive(Default)]
pub(crate) struct Scene {
  /// Name of its workspace, to find it again when workspaces change.
  pub name: String,
  pub windows: Vec<SceneWindow>,

  /// Band its shelf takes, its label included, and that label, while it
  /// has windows on one.
  pub shelf: Option<(RectF, &'static str)>,

  /// Room its workspace is laid out in, while its windows show as laid
  /// out; `None` while they are spread, by the layout or a search.
  pub room: Option<RectF>,
}

impl Scene {
  /// The scene of `workspace`'s windows, keeping the windows of `old`
  /// that are still there, in coordinates starting at screen point
  /// `origin`. `screen_rect` says where a window is on screen.
  ///
  /// Returns it, and whether its windows or their overlays changed, which
  /// calls for registering their thumbnails anew.
  pub fn rebuild(
    mut old: Scene,
    workspace: &OverviewWorkspace,
    origin: (f32, f32),
    screen_rect: impl Fn(&OverviewWindow) -> RectF,
  ) -> (Self, bool) {
    let old_stacking =
      Stacking::of(old.windows.iter().map(|window| &window.preview));
    let mut is_restyled = false;

    let windows = workspace
      .windows
      .iter()
      .map(|window| {
        // A hidden tab sits wherever it was put away: its stack's rect
        // is where it would show.
        let rect = if window.is_hidden_tab {
          RectF::from_rect(&window.rect)
        } else {
          screen_rect(window)
        };
        let reused = old
          .windows
          .iter()
          .position(|old| old.preview.hwnd == window.hwnd)
          .map(|index| old.windows.swap_remove(index));

        let mut scene_window = if let Some(mut reused) = reused {
          reused.preview.refresh_frame();
          reused
        } else {
          let mut preview = Preview::new(
            window.hwnd,
            Tile {
              rect: RectF::default(),
              crop: RectF::new(0.0, 0.0, 1.0, 1.0),
            },
          );
          preview.screen_rect = rect;
          SceneWindow::new(preview, origin)
        };

        scene_window.preview.screen_rect = rect;
        scene_window.preview.is_scrolled_off =
          window.on_screen == OverviewOnScreen::Off;
        scene_window.is_hidden_tab = window.is_hidden_tab;
        scene_window.is_minimized = window.is_minimized;
        is_restyled |= scene_window.preview.restyle(window);
        is_restyled |=
          scene_window.preview.use_placeholder(window.is_minimized);
        scene_window
      })
      .collect::<Vec<_>>();

    let is_changed = is_restyled
      || Stacking::of(windows.iter().map(|window| &window.preview))
        != old_stacking;

    (
      Self {
        name: workspace.name.clone(),
        windows,
        // Laid out again as the scenes are retargeted.
        shelf: None,
        room: old.room,
      },
      is_changed,
    )
  }

  /// Indices of its windows left to right, then top to bottom, by where
  /// they are on screen: the order the arrows step through them in.
  pub fn reading_order(&self) -> Vec<usize> {
    let mut order = (0..self.windows.len()).collect::<Vec<_>>();
    order.sort_by(|a, b| {
      let (a, b) = (
        &self.windows[*a].preview.screen_rect,
        &self.windows[*b].preview.screen_rect,
      );
      a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
    });
    order
  }

  /// Whether any of its windows shows or is fading in.
  pub fn is_seen(&self) -> bool {
    self
      .windows
      .iter()
      .any(|window| window.alpha() > 0.0 || window.alpha_target() > 0.0)
  }

  /// Leaves its windows hidden where they are headed, fading out at
  /// `pace`.
  pub fn keep_hidden(&mut self, pace: &OverviewPace, snap: bool) {
    for window in &mut self.windows {
      let target = window.target();
      window.retarget(&target, 0.0, pace, snap);
    }
  }

  /// Fades its windows out at `pace` where they are now, e.g. as the
  /// overview zooms into another workspace.
  pub fn fade_in_place(&mut self, pace: &OverviewPace, snap: bool) {
    for window in &mut self.windows {
      window.fade_in_place(0.0, pace, snap);
    }
  }

  /// Advances every window by `dt` seconds. Returns whether any is still
  /// moving.
  pub fn step(&mut self, dt: f32) -> bool {
    self
      .windows
      .iter_mut()
      .fold(false, |is_moving, window| window.step(dt) | is_moving)
  }
}

#[cfg(test)]
mod tests {
  use super::{Scene, SceneWindow};
  use crate::{
    overview::{
      layout::{RectF, Tile},
      thumbnails::Preview,
    },
    OverviewPace, OverviewSpringPace,
  };

  const SPRING: OverviewSpringPace = OverviewSpringPace {
    settle_ms: 300.0,
    bounce: 0.0,
  };
  const PACE: OverviewPace = OverviewPace::Spring(SPRING);

  fn window() -> SceneWindow {
    let preview = Preview::new(
      0,
      Tile {
        rect: RectF::default(),
        crop: RectF::new(0.0, 0.0, 1.0, 1.0),
      },
    );
    SceneWindow::new(preview, (0.0, 0.0))
  }

  /// A scene is seen while any window shows or fades in, and kept
  /// hidden it stays where it was headed.
  #[test]
  fn a_scene_is_seen_while_a_window_shows_or_fades_in() {
    let mut scene = Scene {
      windows: vec![window(), window()],
      ..Scene::default()
    };
    assert!(!scene.is_seen());

    let target = RectF::new(10.0, 20.0, 300.0, 200.0);
    scene.windows[1].retarget(&target, 1.0, &PACE, false);
    assert!(scene.is_seen());

    scene.keep_hidden(&PACE, true);
    assert!(!scene.is_seen());
    assert_eq!(scene.windows[1].target(), target);
  }

  /// A scene fading in place heads nowhere: its windows stop where they
  /// are now, mid-flight included, and fade out there.
  #[test]
  fn a_scene_fading_in_place_stays_where_it_is() {
    let mut scene = Scene {
      windows: vec![window()],
      ..Scene::default()
    };
    let far = RectF::new(900.0, 500.0, 400.0, 300.0);
    scene.windows[0].retarget(&far, 1.0, &PACE, true);
    scene.windows[0].retarget(
      &RectF::new(0.0, 0.0, 400.0, 300.0),
      1.0,
      &PACE,
      false,
    );
    scene.step(0.05);
    let here = scene.windows[0].rect();

    scene.fade_in_place(&PACE, false);
    scene.step(1.0);
    assert_eq!(scene.windows[0].rect(), here);
    assert!(scene.windows[0].alpha() < 0.01);
  }

  /// A held window stays where it is until its turn, then pops on its
  /// way: larger for a moment, settling back.
  #[test]
  fn a_held_window_waits_its_turn_then_pops() {
    let mut window = window();
    let start = window.rect();
    window.retarget(
      &RectF::new(500.0, 500.0, 400.0, 300.0),
      1.0,
      &PACE,
      false,
    );
    window.hold_for(0.1, SPRING);

    window.step(0.05);
    assert_eq!(window.rect(), start);
    assert!(window.lift().abs() < f32::EPSILON);

    window.step(0.06);
    assert!(window.lift() > 0.02);
    for _ in 0..60 {
      window.step(1.0 / 60.0);
    }
    assert_ne!(window.rect(), start);
    assert!(window.lift() < 0.01);
  }

  #[test]
  fn a_window_shown_from_its_card_stays_shown_and_flies_on() {
    let mut window = window();
    let scene = RectF::new(200.0, 200.0, 800.0, 600.0);
    // Faded out to the side, as a workspace not shown is.
    window.retarget(&scene, 0.0, &PACE, true);

    let card = RectF::new(10.0, 10.0, 80.0, 60.0);
    window.show_from(&card, &PACE);
    assert_eq!(window.rect(), card);
    assert_eq!(window.target(), scene);
    assert!((window.alpha() - 1.0).abs() < f32::EPSILON);
  }

  #[test]
  fn a_window_appearing_from_the_side_fades_in_on_its_way() {
    let mut window = window();
    let scene = RectF::new(200.0, 200.0, 800.0, 600.0);
    window.retarget(&scene, 1.0, &PACE, false);

    let side = scene.translate(1000.0, 0.0);
    window.appear_from(&side, &PACE);
    assert_eq!(window.rect(), side);
    assert_eq!(window.target(), scene);
    assert!(window.alpha().abs() < f32::EPSILON);

    for _ in 0..60 {
      window.step(1.0 / 60.0);
    }
    assert_eq!(window.rect(), scene);
    assert!((window.alpha() - 1.0).abs() < f32::EPSILON);
  }
}
