//! `Stepper`: the steps of a process in a row (or a column): numbered
//! circles joined by lines, a check on the steps done, a mark on a step in
//! error and a ring around the current one, each with a caption and an
//! optional description.  Steps can be clicked to go back (or anywhere),
//! and a stepper can follow a `Wizard`.

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics, ellipse_path, fit_text};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `State` of a step: decided by `CurrentStep` (`ssAuto`: done before
    /// it, upcoming after), or set.
    #[derive(Default)]
    pub enum StepState {
        #[default]
        Auto => "ssAuto",
        Done => "ssDone",
        Error => "ssError",
        Disabled => "ssDisabled",
    }
}

crate::ccl_enum! {
    /// `Orientation` of a [`Stepper`].
    #[derive(Default)]
    pub enum StepperOrientation {
        #[default]
        Horizontal => "sorHorizontal",
        Vertical => "sorVertical",
    }
}

crate::ccl_enum! {
    /// `Clickable`: which steps a click (or Enter) goes to.
    #[derive(Default)]
    pub enum StepClick {
        /// None: the stepper only shows progress.
        None => "scNone",
        /// The steps done and the current one (going back).
        #[default]
        Done => "scDone",
        /// Every step that is not disabled.
        Any => "scAny",
    }
}

/// How a step shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Done,
    Current,
    Upcoming,
    Error,
    Disabled,
}

/// One step of a [`Stepper`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepItem {
    pub caption: String,
    pub description: String,
    pub state: StepState,
    pub hint: String,
}

impl CollectionItem for StepItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl StepItem {
        Caption: Str (caption);
        Description: Str (description);
        State: Ident (state);
        Hint: Str (hint);
    }
}

/// `OnStepClick`: step `index` was clicked (or chosen with the keyboard);
/// `allow` false stays where it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepClickArgs {
    pub index: i32,
    pub allow: bool,
}

/// What a step shows: caption, description, set state.
#[derive(Clone, Debug, PartialEq)]
pub struct StepView {
    pub caption: String,
    pub description: String,
    pub state: StepState,
}

/// Where a step is drawn (client coordinates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepRects {
    /// The whole step: what a click hits.
    pub cell: Rect,
    pub circle: Rect,
    /// The caption's line; the description's is under it.
    pub caption: Rect,
    pub description: Rect,
}

/// `Stepper`.  `CurrentStep` is the step being done; clicking a step (as
/// `Clickable` allows) fires `OnStepClick`, then makes it current and
/// fires `OnChange` (or moves the `Wizard` there).  Left/Right (Up/Down
/// when vertical), Home and End move the keyboard focus over the steps;
/// Enter or Space chooses the focused one.
#[derive(Debug)]
pub struct Stepper {
    pub ctl: ControlBase,
    steps: Collection<StepItem>,
    current_step: i32,
    pub(crate) orientation: StepperOrientation,
    pub(crate) clickable: StepClick,
    pub(crate) circle_size: i32,
    wizard: Option<ComponentId>,
    /// The wizard's pages (captions) and active page, read at the last
    /// idle cycle.
    wizard_steps: Vec<String>,
    focus: i32,
    down: Option<usize>,
    fade: crate::visuals::HoverFade,
    pub on_step_click: Event<StepClickArgs>,
    pub on_change: Event<()>,
}

impl Default for Stepper {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(420, 72);
        ctl.tab_stop = true;
        Stepper {
            ctl,
            steps: Collection::new(),
            current_step: 0,
            orientation: StepperOrientation::Horizontal,
            clickable: StepClick::Done,
            circle_size: 28,
            wizard: None,
            wizard_steps: Vec::new(),
            focus: -1,
            down: None,
            fade: crate::visuals::HoverFade::new(),
            on_step_click: Event::new(),
            on_change: Event::new(),
        }
    }
}

/// The steps shown while designing a stepper that has none.
const SAMPLE_STEPS: [&str; 4] = ["Account", "Details", "Payment", "Confirm"];

impl Stepper {
    crate::property! {
        /// `Orientation`: steps in a row or a column.
        orientation, set_orientation: StepperOrientation => Dirty::PAINT;
        /// `Clickable`: which steps a click goes to.
        clickable, set_clickable: StepClick;
        /// `CircleSize`: the diameter of a step's circle.
        circle_size, set_circle_size: i32 => Dirty::PAINT;
    }
    /// `Steps`.
    pub fn steps(&self) -> &Collection<StepItem> {
        &self.steps
    }
    pub fn steps_mut(&mut self) -> &mut Collection<StepItem> {
        self.ctl.invalidate();
        &mut self.steps
    }
    /// Adds a step; its index.
    pub fn add_step(
        &mut self,
        caption: impl Into<String>,
        description: impl Into<String>,
    ) -> usize {
        self.ctl.invalidate();
        self.steps.push(StepItem {
            caption: caption.into(),
            description: description.into(),
            ..Default::default()
        })
    }
    /// `CurrentStep`: the step being done (-1: none yet; the count: all done).
    pub fn current_step(&self) -> i32 {
        self.current_step
    }
    /// `CurrentStep` from code: no events.
    pub fn set_current_step(&mut self, i: i32) {
        let i = i.max(-1);
        if i != self.current_step {
            self.current_step = i;
            self.ctl.invalidate();
        }
    }
    /// `Wizard`: the wizard this stepper follows (its pages are the steps
    /// when `Steps` is empty; its active page is the current step).
    pub fn wizard(&self) -> Option<ComponentId> {
        self.wizard
    }
    pub fn set_wizard(&mut self, w: Option<ComponentId>) {
        if w != self.wizard {
            self.wizard = w;
            self.wizard_steps.clear();
            self.ctl.invalidate();
        }
    }
    /// The step with the keyboard focus.
    pub fn focused_step(&self) -> i32 {
        // `max(0)`: with no steps `clamp(0, -1)` would panic (a focused, empty stepper paints).
        if self.focus >= 0 {
            self.focus
        } else {
            self.current_step
                .clamp(0, (self.step_count() as i32 - 1).max(0))
        }
    }
    /// The steps shown: `Steps`, else the wizard's pages, else (while
    /// designing) a sample.
    pub fn views(&self) -> Vec<StepView> {
        if !self.steps.is_empty() {
            return self
                .steps
                .iter()
                .map(|s| StepView {
                    caption: s.caption.clone(),
                    description: s.description.clone(),
                    state: s.state,
                })
                .collect();
        }
        let names: Vec<String> = if !self.wizard_steps.is_empty() {
            self.wizard_steps.clone()
        } else if self.ctl.base.is_designing() {
            SAMPLE_STEPS.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        };
        names
            .into_iter()
            .map(|caption| StepView {
                caption,
                description: String::new(),
                state: StepState::Auto,
            })
            .collect()
    }
    pub fn step_count(&self) -> usize {
        if !self.steps.is_empty() {
            self.steps.len()
        } else if !self.wizard_steps.is_empty() {
            self.wizard_steps.len()
        } else if self.ctl.base.is_designing() {
            SAMPLE_STEPS.len()
        } else {
            0
        }
    }
    /// How step `i` shows.
    pub fn status(&self, i: usize) -> StepStatus {
        let state = self.steps.get(i).map_or(StepState::Auto, |s| s.state);
        match state {
            StepState::Error => StepStatus::Error,
            StepState::Disabled => StepStatus::Disabled,
            _ if i as i32 == self.current_step => StepStatus::Current,
            StepState::Done => StepStatus::Done,
            _ if (i as i32) < self.current_step => StepStatus::Done,
            _ => StepStatus::Upcoming,
        }
    }
    /// Whether a click may go to step `i`.
    pub fn is_clickable(&self, i: usize) -> bool {
        if i >= self.step_count() {
            return false;
        }
        match (self.clickable, self.status(i)) {
            (StepClick::None, _) | (_, StepStatus::Disabled) => false,
            (StepClick::Any, _) => true,
            (StepClick::Done, s) => {
                matches!(s, StepStatus::Done | StepStatus::Current)
                    || (i as i32) < self.current_step
            }
        }
    }
    fn vertical(&self) -> bool {
        self.orientation == StepperOrientation::Vertical
    }
    /// The rectangles of every step for text of height `line`.
    pub fn step_rects(&self, line: i32) -> Vec<StepRects> {
        let n = self.step_count() as i32;
        if n == 0 {
            return Vec::new();
        }
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let d = self.circle_size.max(12);
        (0..n)
            .map(|i| {
                if self.vertical() {
                    let slot = (h / n).max(d + 8);
                    let cell = Rect::bounds(0, i * slot, w, slot);
                    let circle = Rect::bounds(4, cell.top + 4, d, d);
                    let tx = circle.right + 12;
                    let cap_top = circle.top + (d - line) / 2;
                    let caption = Rect::new(tx, cap_top, w - 4, cap_top + line);
                    let description =
                        Rect::new(tx, caption.bottom + 2, w - 4, caption.bottom + 2 + line);
                    StepRects {
                        cell,
                        circle,
                        caption,
                        description,
                    }
                } else {
                    let slot = w / n;
                    let cell =
                        Rect::bounds(i * slot, 0, if i == n - 1 { w - i * slot } else { slot }, h);
                    let circle = Rect::bounds(cell.left + (cell.width() - d) / 2, 4, d, d);
                    let caption = Rect::new(
                        cell.left + 2,
                        circle.bottom + 6,
                        cell.right - 2,
                        circle.bottom + 6 + line,
                    );
                    let description = Rect::new(
                        cell.left + 2,
                        caption.bottom + 1,
                        cell.right - 2,
                        caption.bottom + 1 + line,
                    );
                    StepRects {
                        cell,
                        circle,
                        caption,
                        description,
                    }
                }
            })
            .collect()
    }
    /// The step at a point, with `app`'s metrics.
    pub fn step_at(&self, app: &App, p: Point) -> Option<usize> {
        let line = app
            .metrics()
            .text_height(&app.effective_font(self.ctl.base.id()));
        self.step_rects(line)
            .iter()
            .position(|r| r.cell.contains(p))
    }
    /// Goes to step `i` as a click does: `OnStepClick` (which may refuse),
    /// then the wizard moves there, or `CurrentStep` and `OnChange`.
    /// Whether it went.
    pub fn click_step(&mut self, app: &mut App, i: usize) -> bool {
        if !self.is_clickable(i) {
            return false;
        }
        self.focus = i as i32;
        let mut a = StepClickArgs {
            index: i as i32,
            allow: true,
        };
        crate::fire!(self.on_step_click, app, self, &mut a);
        if !a.allow {
            return false;
        }
        #[cfg(feature = "wizard")]
        if let Some(w) = self
            .wizard
            .filter(|w| app.get::<crate::wizard::Wizard>(*w).is_some())
        {
            let moved = app
                .with_taken_as::<crate::wizard::Wizard, _>(w, |app, wz| {
                    let page = wz.pages(app).get(i).copied();
                    page.is_some() && wz.go_to(app, page)
                })
                .unwrap_or(false);
            if moved {
                self.follow_wizard(app);
            }
            return moved;
        }
        if i as i32 != self.current_step {
            self.set_current_step(i as i32);
            crate::fire!(self.on_change, app, self, &mut ());
        }
        true
    }
    /// Reads the wizard's pages and active page; `OnChange` when the
    /// active page moved.
    fn follow_wizard(&mut self, app: &mut App) {
        #[cfg(feature = "wizard")]
        {
            let Some(w) = self.wizard else { return };
            let Some(wz) = app.get::<crate::wizard::Wizard>(w) else {
                self.wizard_steps.clear();
                return;
            };
            let pages = wz.pages(app);
            let names: Vec<String> = pages
                .iter()
                .map(|p| {
                    app.get::<crate::wizard::WizardPage>(*p)
                        .map(|x| x.caption().replace('&', ""))
                        .unwrap_or_default()
                })
                .collect();
            let active = wz
                .active_page()
                .and_then(|a| pages.iter().position(|p| *p == a))
                .map_or(-1, |i| i as i32);
            if names != self.wizard_steps {
                self.wizard_steps = names;
                self.ctl.invalidate();
            }
            if active != self.current_step {
                self.set_current_step(active);
                crate::fire!(self.on_change, app, self, &mut ());
            }
        }
        #[cfg(not(feature = "wizard"))]
        let _ = app;
    }
    fn move_focus(&mut self, to: i32) {
        let n = self.step_count() as i32;
        if n == 0 {
            return;
        }
        let to = to.clamp(0, n - 1);
        if to != self.focused_step() || self.focus < 0 {
            self.focus = to;
            self.ctl.invalidate();
        }
    }
}

crate::impl_component!(Stepper, class = "Stepper", control = ctl);

impl Component for Stepper {
    fn wants_idle(&self) -> bool {
        self.wizard.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        self.follow_wizard(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.follow_wizard(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.wizard == Some(component) {
            self.wizard = None;
            self.wizard_steps.clear();
            self.ctl.invalidate();
        }
    }
}

/// The colors of a step: circle fill, circle ring, mark (number, check),
/// caption.
fn step_colors(
    s: StepStatus,
    back: Color,
    text: Color,
    enabled: bool,
) -> (Option<Color>, Option<Color>, Color, Color) {
    let hc = crate::visuals::hc();
    let dark = crate::styles::is_dark();
    let muted = crate::visuals::mix(text, back, 0.45);
    let accent = if hc {
        Color::HIGHLIGHT
    } else if dark {
        crate::graphics::blend_colors(Color::ACCENT, Color::WHITE, 0.3)
    } else {
        Color::ACCENT
    };
    let on_accent = if hc {
        Color::HIGHLIGHT_TEXT
    } else if dark {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let error = if hc {
        Color::WINDOW_TEXT
    } else if dark {
        Color::Rgb(255, 153, 164)
    } else {
        Color::Rgb(196, 43, 28)
    };
    if !enabled {
        return (
            None,
            Some(Color::GRAY_TEXT),
            Color::GRAY_TEXT,
            Color::GRAY_TEXT,
        );
    }
    match s {
        StepStatus::Done => (Some(accent), None, on_accent, text),
        StepStatus::Current => (
            None,
            Some(accent),
            if hc { Color::WINDOW_TEXT } else { accent },
            text,
        ),
        StepStatus::Upcoming => (
            None,
            Some(if hc {
                Color::WINDOW_TEXT
            } else {
                crate::visuals::mix(text, back, 0.6)
            }),
            if hc { Color::WINDOW_TEXT } else { muted },
            if hc { Color::WINDOW_TEXT } else { muted },
        ),
        StepStatus::Error => {
            if hc {
                (
                    None,
                    Some(Color::WINDOW_TEXT),
                    Color::WINDOW_TEXT,
                    Color::WINDOW_TEXT,
                )
            } else {
                (
                    Some(error),
                    None,
                    if dark { Color::BLACK } else { Color::WHITE },
                    error,
                )
            }
        }
        StepStatus::Disabled => (
            None,
            Some(Color::GRAY_TEXT),
            Color::GRAY_TEXT,
            Color::GRAY_TEXT,
        ),
    }
}

fn disc(c: &mut dyn Canvas, r: Rect, inset: f64, color: Color) {
    let (l, t, rr, b) = (
        f64::from(r.left) + inset,
        f64::from(r.top) + inset,
        f64::from(r.right) - inset,
        f64::from(r.bottom) - inset,
    );
    c.fill_path(&[ellipse_path(l, t, rr, b)], color, FillRule::NonZero);
}

fn ring(c: &mut dyn Canvas, r: Rect, width: f64, color: Color) {
    let (l, t, rr, b) = (
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
    );
    c.fill_path(
        &[
            ellipse_path(l, t, rr, b),
            ellipse_path(l + width, t + width, rr - width, b - width),
        ],
        color,
        FillRule::EvenOdd,
    );
}

fn stroke(c: &mut dyn Canvas, pts: &[PointF], width: i32, color: Color) {
    let pen = crate::graphics::Pen {
        color,
        width,
        ..Default::default()
    };
    c.fill_path(
        &crate::graphics::stroke_outline(pts, false, &pen),
        color,
        FillRule::NonZero,
    );
}

impl Control for Stepper {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        self.clickable != StepClick::None
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let line = m.text_height(self.ctl.font());
        let has_desc = self.steps.iter().any(|s| !s.description.is_empty());
        let n = self.step_count().max(1) as i32;
        Some(if self.vertical() {
            Size::new(
                self.ctl.width(),
                n * (self.circle_size + 8).max(line * if has_desc { 2 } else { 1 } + 16),
            )
        } else {
            Size::new(
                self.ctl.width(),
                self.circle_size + 14 + line * if has_desc { 2 } else { 1 },
            )
        })
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down = self
                .step_at(app, Point::new(args.x, args.y))
                .filter(|i| self.is_clickable(*i));
            if self.down.is_some() {
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(i) = self.down.take() {
            self.ctl.invalidate();
            if self.step_at(app, Point::new(args.x, args.y)) == Some(i) {
                self.click_step(app, i);
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self
            .step_at(app, Point::new(args.x, args.y))
            .filter(|i| self.is_clickable(*i))
            .map(|i| i as i32);
        crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.step_count() as i32;
        if n == 0 {
            return;
        }
        let f = self.focused_step();
        let (back, fwd) = if self.vertical() {
            (VirtualKey::UP, VirtualKey::DOWN)
        } else {
            (VirtualKey::LEFT, VirtualKey::RIGHT)
        };
        match args.key {
            Some(k) if k == back => self.move_focus(f - 1),
            Some(k) if k == fwd => self.move_focus(f + 1),
            Some(VirtualKey::HOME) => self.move_focus(0),
            Some(VirtualKey::END) => self.move_focus(n - 1),
            Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN) => {
                self.click_step(app, f as usize);
            }
            _ => return,
        }
        args.key = None;
    }
    fn do_exit(&mut self, app: &mut App) {
        self.focus = -1;
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let views = self.views();
        if views.is_empty() {
            return;
        }
        let text = if crate::visuals::hc() || info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        let line = c.text_height(&info.font);
        let rects = self.step_rects(line);
        let coarse = c.character_cell().is_some();
        let bold = info.font.clone().with_style(FontStyle::Bold);
        let accent_line = if crate::visuals::hc() {
            Color::HIGHLIGHT
        } else if crate::styles::is_dark() {
            crate::graphics::blend_colors(Color::ACCENT, Color::WHITE, 0.3)
        } else {
            Color::ACCENT
        };
        let plain_line = if crate::visuals::hc() {
            if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            }
        } else {
            crate::visuals::mix(text, info.color, 0.78)
        };
        let focus = crate::visuals::focus_visible(info).then(|| self.focused_step());
        let old = c.set_antialias(true);
        // The connectors first, under the circles.
        if !coarse {
            for i in 0..rects.len().saturating_sub(1) {
                let (a, b) = (rects[i].circle, rects[i + 1].circle);
                let done = matches!(self.status(i), StepStatus::Done)
                    && !matches!(self.status(i + 1), StepStatus::Disabled);
                let color = if done && info.enabled {
                    accent_line
                } else {
                    plain_line
                };
                if self.vertical() {
                    let x = a.left + a.width() / 2 - 1;
                    let (y0, y1) = (a.bottom + 4, b.top - 4);
                    if y1 > y0 {
                        c.fill_rect(Rect::new(x, y0, x + 2, y1), color);
                    }
                } else {
                    let y = a.top + a.height() / 2 - 1;
                    let (x0, x1) = (a.right + 6, b.left - 6);
                    if x1 > x0 {
                        c.fill_rect(Rect::new(x0, y, x1, y + 2), color);
                    }
                }
            }
        }
        for (i, (v, sr)) in views.iter().zip(&rects).enumerate() {
            let status = self.status(i);
            let (fill, ring_c, mark, cap) = step_colors(status, info.color, text, info.enabled);
            let cr = sr.circle;
            if coarse {
                let s = match status {
                    StepStatus::Done => "(v)".to_string(),
                    StepStatus::Error => "(!)".to_string(),
                    StepStatus::Current => format!("[{}]", i + 1),
                    _ => format!("({})", i + 1),
                };
                c.text_out(Point::new(cr.left, cr.top), &s, &info.font, cap);
            } else {
                let hot = if info.enabled {
                    self.fade.level(i as i32)
                } else {
                    0.0
                };
                if hot > 0.0 || self.down == Some(i) {
                    let halo = if crate::visuals::hc() {
                        Color::HIGHLIGHT
                    } else {
                        crate::visuals::mix(
                            info.color,
                            accent_line,
                            if self.down == Some(i) {
                                0.28
                            } else {
                                0.16 * hot
                            },
                        )
                    };
                    if crate::visuals::hc() {
                        ring(c, cr.inflate(4, 4), 2.0, halo);
                    } else {
                        disc(c, cr.inflate(4, 4), 0.0, halo);
                        disc(c, cr, 0.0, info.color);
                    }
                }
                if let Some(f) = fill {
                    disc(c, cr, 0.0, f);
                }
                if let Some(rc) = ring_c {
                    ring(
                        c,
                        cr,
                        if status == StepStatus::Current {
                            2.5
                        } else {
                            1.5
                        },
                        rc,
                    );
                }
                let d = f64::from(cr.width());
                let (cx, cy) = (f64::from(cr.left) + d / 2.0, f64::from(cr.top) + d / 2.0);
                let pw = ((d / 12.0).round() as i32).max(2);
                match status {
                    StepStatus::Done => {
                        let k = d / 28.0;
                        stroke(
                            c,
                            &[
                                (cx - 6.0 * k, cy + 0.5 * k),
                                (cx - 2.0 * k, cy + 4.5 * k),
                                (cx + 6.5 * k, cy - 4.5 * k),
                            ],
                            pw,
                            mark,
                        );
                    }
                    StepStatus::Error => {
                        let k = d / 28.0;
                        stroke(c, &[(cx, cy - 6.5 * k), (cx, cy + 1.5 * k)], pw, mark);
                        disc(
                            c,
                            Rect::bounds(
                                (cx - 1.6 * k).round() as i32,
                                (cy + 4.0 * k).round() as i32,
                                (3.2 * k).round().max(2.0) as i32,
                                (3.2 * k).round().max(2.0) as i32,
                            ),
                            0.0,
                            mark,
                        );
                    }
                    _ => {
                        let f = if status == StepStatus::Current {
                            &bold
                        } else {
                            &info.font
                        };
                        c.text_rect(
                            cr,
                            &(i + 1).to_string(),
                            f,
                            mark,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                }
            }
            let cap_font = if status == StepStatus::Current {
                &bold
            } else {
                &info.font
            };
            let align = if self.vertical() {
                Alignment::LeftJustify
            } else {
                Alignment::Center
            };
            let cap_rect = sr.caption;
            c.text_rect(
                cap_rect,
                &fit_text(c, &v.caption, cap_rect.width().max(0), cap_font),
                cap_font,
                cap,
                align,
                TextLayout::Center,
            );
            if !v.description.is_empty() {
                let dc = if crate::visuals::hc() || !info.enabled {
                    cap
                } else {
                    crate::visuals::mix(text, info.color, 0.4)
                };
                c.text_rect(
                    sr.description,
                    &fit_text(c, &v.description, sr.description.width().max(0), &info.font),
                    &info.font,
                    dc,
                    align,
                    TextLayout::Center,
                );
            }
            if focus == Some(i as i32) && !coarse {
                c.set_antialias(old);
                crate::visuals::draw_focus_ring(c, cr.inflate(4, 4), cr.width() / 2 + 4);
                c.set_antialias(true);
            }
        }
        c.set_antialias(old);
    }
}

crate::published! {
    impl Stepper {
        @base ctl;
        Steps: Collection (steps);
        CurrentStep: Int { get(s) s.current_step; set(s, v) s.set_current_step(v); }
        Orientation: Ident (orientation, set_orientation);
        Clickable: Ident (clickable, set_clickable);
        CircleSize: Int (circle_size, set_circle_size);
        Wizard: Ref { get(s) s.wizard; set(s, v) s.set_wizard(v); }
        OnStepClick: Event (on_step_click);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::event::register_args_type::<StepClickArgs>("ccl::stepper::StepClickArgs");
    classes.register::<Stepper>();
}

/// A list of steps: each an item named "Step 2 of 4: Details", with its
/// state, selected when current; clickable steps can be pressed.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::AccessibleRole as R;
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    set_class_accessible_items::<Stepper>(|s, app, out| {
        let line = app
            .metrics()
            .text_height(&app.effective_font(s.ctl.base.id()));
        let rects = s.step_rects(line);
        let views = s.views();
        let n = views.len();
        for (i, v) in views.iter().enumerate() {
            let status = s.status(i);
            let word = match status {
                StepStatus::Done => "done",
                StepStatus::Current => "current",
                StepStatus::Upcoming => "not started",
                StepStatus::Error => "error",
                StepStatus::Disabled => "unavailable",
            };
            let mut it = AccessibleItem::new(
                i as u32,
                R::ListItem,
                format!("Step {} of {n}: {}", i + 1, v.caption),
            )
            .with_bounds(rects.get(i).map(|r| r.cell).unwrap_or_default())
            .selected(status == StepStatus::Current);
            if s.is_clickable(i) {
                it = it.with_actions(AccessActions::CLICK);
            }
            it.value = Some(word.to_string());
            it.description = v.description.clone();
            it.states.unavailable = status == StepStatus::Disabled;
            it.states.focused = s.ctl.focused && s.focused_step() == i as i32;
            out.push(it);
        }
    });
    set_class_accessible_action::<Stepper>(|s, app, item, a| {
        let i = item? as usize;
        Some(*a == AccessAction::Click && s.click_step(app, i))
    });
}
