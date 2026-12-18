//! Focus, hover and high contrast for the controls CCL paints itself
//! (toggle switch, tab bar, navigation pane, button groups, speed
//! buttons, ...): one look for all of them.
//!
//! * **Focus ring.**  [`draw_focus_ring`] draws a 2 pixel ring (logical
//!   pixels: 4 device pixels at 200 %) in `clAccent` (the system's window
//!   text color in high contrast) with a 1 pixel inner line in `clWindow`
//!   that keeps it apart from whatever it surrounds; rounded where the
//!   control is.  [`focus_visible`] says whether to draw it: only for the
//!   control with the keyboard focus *and* while the form shows keyboard
//!   cues.  As on Windows a form starts with them hidden after mouse
//!   activation (`UISF_HIDEFOCUS`); Tab, the arrow keys or Alt show them,
//!   and a mouse press hides them again for the control it focuses (the
//!   WinUI rule: a click does not draw the ring, Tab does).  The state is
//!   per form ([`App::focus_cues_visible`]); the Win32 widgetset keeps the
//!   native one (`WM_CHANGEUISTATE` / `WM_UPDATEUISTATE`), the text
//!   widgetset a settable one for tests.
//! * **Hover.**  [`HoverFade`] fades an item's hover color in and out
//!   over [`HOVER_FADE_MS`] milliseconds.  Nothing runs while nothing is
//!   hovered: a control that starts a fade registers itself with
//!   [`animate`], and the application's idle cycle repaints it until the
//!   fade is over ([`animating`] shortens the wait meanwhile).  With
//!   reduced motion ([`crate::utils::reduced_motion`]) or in high contrast
//!   the colors switch at once.
//! * **High contrast.**  [`hc`] answers cheaply (a thread-local read)
//!   whether the high contrast colors are in effect; paint code then uses
//!   only system colors, solid fills and visible borders ([`item_colors`],
//!   [`border_color`], [`mix`]).

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::PaintInfo;
use crate::graphics::{Canvas, FillRule, PointF, round_rect_path};
use crate::types::{Color, Rect, SystemColor, VirtualKey};

// ---------------------------------------------------------------------------
// High contrast
// ---------------------------------------------------------------------------

thread_local! {
    /// 0: none, 1: off, 2: on ([`set_high_contrast_override`]).
    static HC_OVERRIDE: Cell<u8> = const { Cell::new(0) };
    /// What the style manager last applied: 0 unknown, 1 off, 2 on.
    static HC_STYLE: Cell<u8> = const { Cell::new(0) };
    /// The system's setting, cached: 0 not asked yet, 1 off, 2 on.
    static HC_SYSTEM: Cell<u8> = const { Cell::new(0) };
    /// Whether the form of the control being painted shows keyboard cues
    /// (set by [`App::paint_info`] for the focused control).
    static FOCUS_CUES: Cell<bool> = const { Cell::new(true) };
    /// What the keyboard cues are before a key or a press has said (see [`set_default_focus_cues`]).
    static DEFAULT_CUES: Cell<Option<bool>> = const { Cell::new(None) };
    /// 0: follow [`crate::utils::reduced_motion`], 1: animate, 2: do not
    /// ([`set_motion_override`]).
    static MOTION_OVERRIDE: Cell<u8> = const { Cell::new(0) };
    /// Controls fading a hover color, and until when.
    static FADES: RefCell<Vec<(ComponentId, Instant)>> = const { RefCell::new(Vec::new()) };
}

fn tri(v: Option<bool>) -> u8 {
    match v {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

/// Whether high contrast colors are in effect: the override
/// ([`set_high_contrast_override`]), else what the style manager applied
/// (it follows the desktop's high contrast mode), else the system's
/// setting (`SPI_GETHIGHCONTRAST`).  A thread-local read: paint code asks
/// freely.
#[inline]
pub fn hc() -> bool {
    match HC_OVERRIDE.with(Cell::get) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    match HC_STYLE.with(Cell::get) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    system_hc()
}

#[inline(never)]
fn system_hc() -> bool {
    let v = HC_SYSTEM.with(Cell::get);
    if v != 0 {
        return v == 2;
    }
    let on = os_high_contrast();
    HC_SYSTEM.with(|c| c.set(tri(Some(on))));
    on
}

#[cfg(windows)]
fn os_high_contrast() -> bool {
    crate::widgetsets::win32::theme::high_contrast()
}
#[cfg(not(windows))]
fn os_high_contrast() -> bool {
    false
}

/// Forces [`hc`] on or off for this thread (`None`: follow the style and
/// the system again).  For tests and previews.
pub fn set_high_contrast_override(v: Option<bool>) {
    HC_OVERRIDE.with(|c| c.set(tri(v)));
}

/// The style manager applied high contrast colors (`true`) or others.
pub(crate) fn note_high_contrast(on: bool) {
    HC_STYLE.with(|c| c.set(tri(Some(on))));
}

/// A system setting changed: ask the system again next time.
pub(crate) fn settings_changed() {
    HC_SYSTEM.with(|c| c.set(0));
}

/// Whether hover fades and other decorative animations run: not with
/// reduced motion, not in high contrast (no blended colors there).
pub fn animations_enabled() -> bool {
    match MOTION_OVERRIDE.with(Cell::get) {
        1 => !hc(),
        2 => false,
        _ => !hc() && !crate::utils::reduced_motion(),
    }
}

/// Whether this thread's controls fade (`Some(false)`: switch at once, as
/// with reduced motion), whatever [`crate::utils::reduced_motion`] says;
/// `None` follows it again.  For tests and previews: unlike
/// [`crate::utils::set_reduced_motion`] it touches no other thread.
pub fn set_motion_override(animate: Option<bool>) {
    MOTION_OVERRIDE.with(|c| {
        c.set(match animate {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        })
    });
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// `a` mixed with `t` (0..=1) of `b`; in high contrast no mixed color:
/// `b` from half way, else `a`.
pub fn mix(a: Color, b: Color, t: f64) -> Color {
    if t <= 0.0 {
        a
    } else if t >= 1.0 {
        b
    } else if hc() {
        if t >= 0.5 { b } else { a }
    } else {
        crate::graphics::blend_colors(a, b, t)
    }
}

/// The color of a control's outline: in high contrast the window text
/// color (every boundary visible), else `normal`.
pub fn border_color(normal: Color) -> Color {
    if hc() { Color::WINDOW_TEXT } else { normal }
}

/// Text of an item: `clBtnText`, `clGrayText` when disabled.
pub fn text_color(enabled: bool) -> Color {
    if enabled {
        Color::BTN_TEXT
    } else {
        Color::GRAY_TEXT
    }
}

/// The state of a painted item (a tab, a page button, a group button).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemState {
    /// Selected, checked or active.
    pub selected: bool,
    /// Held down by the mouse.
    pub down: bool,
    /// How hot it is: 0 (not hovered) to 1 (hovered), from [`HoverFade`].
    pub hot: f64,
    pub enabled: bool,
}

/// How an item is painted: fill, optional frame, text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemColors {
    pub fill: Color,
    pub frame: Option<Color>,
    pub text: Color,
}

/// The colors of an item over `base` (the fill of an item that is
/// neither hot nor selected).  A disabled item is never hot.  In high
/// contrast: selected and pressed items are `clHighlight` with
/// `clHighlightText`, a hot one gets a `clHighlight` frame, everything
/// else the plain system colors.
pub fn item_colors(s: ItemState, base: Color) -> ItemColors {
    let hot = if s.enabled {
        s.hot.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if hc() {
        return if !s.enabled {
            ItemColors {
                fill: base,
                frame: s.selected.then_some(Color::GRAY_TEXT),
                text: Color::GRAY_TEXT,
            }
        } else if s.selected || s.down {
            ItemColors {
                fill: Color::HIGHLIGHT,
                frame: None,
                text: Color::HIGHLIGHT_TEXT,
            }
        } else if hot >= 0.5 {
            ItemColors {
                fill: base,
                frame: Some(Color::HIGHLIGHT),
                text: Color::BTN_TEXT,
            }
        } else {
            ItemColors {
                fill: base,
                frame: None,
                text: Color::BTN_TEXT,
            }
        };
    }
    let text = text_color(s.enabled);
    if s.down || (s.selected && s.enabled) {
        ItemColors {
            fill: crate::comctrls::down_fill(),
            frame: Some(crate::comctrls::down_frame()),
            text,
        }
    } else if s.selected {
        ItemColors {
            fill: crate::comctrls::down_fill(),
            frame: None,
            text,
        }
    } else if hot > 0.0 {
        ItemColors {
            fill: mix(base, crate::comctrls::hot_fill(), hot),
            frame: Some(mix(base, crate::comctrls::hot_frame(), hot)),
            text,
        }
    } else {
        ItemColors {
            fill: base,
            frame: None,
            text,
        }
    }
}

// ---------------------------------------------------------------------------
// Focus ring
// ---------------------------------------------------------------------------

/// The ring's width in logical pixels (the canvas scales it with the DPI).
pub const FOCUS_RING_WIDTH: i32 = 2;

/// The ring's width in logical pixels now: 2, 3 in high contrast.
pub fn focus_ring_width() -> i32 {
    if hc() {
        FOCUS_RING_WIDTH + 1
    } else {
        FOCUS_RING_WIDTH
    }
}

/// The ring's color: `clAccent`, lightened on a dark palette so that it
/// stands out there too; the window text color in high contrast.
pub fn focus_ring_color() -> Color {
    if hc() {
        Color::WINDOW_TEXT
    } else if let Some(t) = chrome_tokens() {
        t.focus_ring
    } else if crate::styles::is_dark() {
        crate::graphics::blend_colors(Color::ACCENT, Color::WHITE, 0.35)
    } else {
        Color::ACCENT
    }
}

/// The 1 pixel line inside the ring that keeps it apart from what it
/// surrounds.
pub fn focus_ring_inner_color() -> Color {
    Color::WINDOW
}

/// The keyboard cues' state until a key or a press changes it: `Some(false)` on a touch host (no focus ring on a
/// control focused by the program or by a finger until Tab or an arrow key is used), `None`: shown.
pub fn set_default_focus_cues(v: Option<bool>) {
    DEFAULT_CUES.with(|c| c.set(v));
}

/// Whether the form of the control being painted shows keyboard cues
/// (what [`App::paint_info`] found for the focused control).
pub fn focus_cues_for_paint() -> bool {
    FOCUS_CUES.with(Cell::get)
}

/// Sets what [`focus_cues_for_paint`] says (offscreen painting, tests);
/// returns the previous value.
pub fn set_focus_cues_for_paint(on: bool) -> bool {
    FOCUS_CUES.with(|c| c.replace(on))
}

/// Whether a control painting with `info` draws its focus ring: it has
/// the keyboard focus and its form shows keyboard cues.
pub fn focus_visible(info: &PaintInfo) -> bool {
    info.focused && focus_cues_for_paint()
}

/// Draws the focus ring with its outer edge on `r`, corners rounded by
/// `radius` (0: square).  Nothing on a character-cell canvas (the text
/// widgetset shows focus its own way).
pub fn draw_focus_ring(c: &mut dyn Canvas, r: Rect, radius: i32) {
    let fw = focus_ring_width();
    if c.character_cell().is_some() || r.width() <= 2 * fw || r.height() <= 2 * fw {
        return;
    }
    let (outer, inner) = (focus_ring_color(), focus_ring_inner_color());
    let w = focus_ring_width();
    if radius <= 0 {
        c.fill_rect(Rect::new(r.left, r.top, r.right, r.top + w), outer);
        c.fill_rect(Rect::new(r.left, r.bottom - w, r.right, r.bottom), outer);
        c.fill_rect(
            Rect::new(r.left, r.top + w, r.left + w, r.bottom - w),
            outer,
        );
        c.fill_rect(
            Rect::new(r.right - w, r.top + w, r.right, r.bottom - w),
            outer,
        );
        c.frame_rect(r.inflate(-w, -w), inner);
        return;
    }
    let ring = |l: f64, t: f64, rr: f64, b: f64, rad: f64, width: f64| -> Vec<Vec<PointF>> {
        let i = width;
        vec![
            round_rect_path(l, t, rr, b, rad, rad),
            round_rect_path(
                l + i,
                t + i,
                rr - i,
                b - i,
                (rad - i).max(0.0),
                (rad - i).max(0.0),
            ),
        ]
    };
    let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
    let rad = f64::from(radius).min(f64::from(r.width().min(r.height())) / 2.0);
    let old = c.set_antialias(true);
    c.fill_path(
        &ring(l, t, rr, b, rad, f64::from(w)),
        outer,
        FillRule::EvenOdd,
    );
    let wf = f64::from(w);
    c.fill_path(
        &ring(l + wf, t + wf, rr - wf, b - wf, (rad - wf).max(0.0), 1.0),
        inner,
        FillRule::EvenOdd,
    );
    c.set_antialias(old);
}

/// [`draw_focus_ring`] when [`focus_visible`]; whether it drew.
pub fn focus_ring(c: &mut dyn Canvas, info: &PaintInfo, r: Rect, radius: i32) -> bool {
    if !focus_visible(info) || c.character_cell().is_some() {
        return false;
    }
    draw_focus_ring(c, r, radius);
    true
}

impl App {
    /// Whether form `form` (the top-level form of a control is used) shows
    /// keyboard cues now: focus rings and the like.  Hidden after a mouse
    /// press, shown after Tab, the arrow keys or Alt; until either
    /// happened, the widgetset's state (Windows: `UISF_HIDEFOCUS` of the
    /// window), else shown.
    pub fn focus_cues_visible(&self, form: ComponentId) -> bool {
        let form = self.parent_form(form).unwrap_or(form);
        match self.screen.focus_cues.iter().find(|(f, _)| *f == form) {
            Some((_, v)) => *v,
            // (While the widgetset paints it is taken out of the application: the default answers then.)
            None => self
                .ws_ref()
                .and_then(|ws| ws.keyboard_cues(form))
                .or_else(|| DEFAULT_CUES.with(Cell::get))
                .unwrap_or(true),
        }
    }

    /// Shows or hides the keyboard cues of `form` (as Tab or a mouse press
    /// do); the focused control repaints.
    pub fn set_focus_cues_visible(&mut self, form: ComponentId, on: bool) {
        let form = self.parent_form(form).unwrap_or(form);
        let before = self.focus_cues_visible(form);
        match self.screen.focus_cues.iter_mut().find(|(f, _)| *f == form) {
            Some(e) => e.1 = on,
            None => {
                // Forget forms that are gone.
                let mut cues = std::mem::take(&mut self.screen.focus_cues);
                cues.retain(|(f, _)| self.registry.get_dyn(*f).is_some());
                cues.push((form, on));
                self.screen.focus_cues = cues;
            }
        }
        if on && let Some(ws) = self.ws_opt_mut() {
            ws.show_keyboard_cues(form);
        }
        if before != on
            && let Some(f) = self.screen.focused
        {
            self.invalidate(f);
        }
    }

    /// A key went down: Tab, the arrow keys and Alt show the keyboard cues
    /// of the form that gets it.
    pub(crate) fn note_keyboard_navigation(&mut self, key: VirtualKey) {
        let nav = matches!(
            key,
            VirtualKey::TAB
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
        ) || matches!(key.0, 0x12 | 0xA4 | 0xA5 | 0x75);
        if !nav {
            return;
        }
        let form = self
            .screen
            .focused
            .and_then(|f| self.parent_form(f))
            .or(self.screen.active_form);
        if let Some(form) = form
            && !self.screen.focus_cues.contains(&(form, true))
        {
            self.set_focus_cues_visible(form, true);
        }
    }

    /// A mouse button went down on `form`: the control it focuses shows
    /// no focus ring.
    pub(crate) fn note_pointer_down(&mut self, form: ComponentId) {
        let form = self.parent_form(form).unwrap_or(form);
        if !self.screen.focus_cues.contains(&(form, false)) {
            self.set_focus_cues_visible(form, false);
        }
    }

    /// For [`App::paint_info`]: whether control `id`, focused, shows its
    /// focus ring.
    pub(crate) fn select_focus_cues(&self, id: ComponentId, focused: bool) {
        if focused {
            let form = self.parent_form(id).unwrap_or(id);
            FOCUS_CUES.with(|c| c.set(self.focus_cues_visible(form)));
        }
    }
}

// ---------------------------------------------------------------------------
// Chrome look (the IDE's design tokens on CCL-drawn controls)
// ---------------------------------------------------------------------------

/// The design tokens when the control being painted takes the tokens'
/// chrome: the program opted in ([`crate::styles::tokens::set_chrome`]),
/// the control has no style of its own (a designed form in its project's
/// style keeps that style's look) and high contrast is off (system colors
/// only).  `None`: paint the platform / style look.
pub fn chrome_tokens() -> Option<std::rc::Rc<crate::styles::tokens::DesignTokens>> {
    if !crate::styles::tokens::chrome() || crate::styles::painting_styled() || hc() {
        return None;
    }
    Some(crate::styles::tokens::current())
}

/// The corner radius of CCL-drawn buttons and edits: the small radius token
/// in the chrome, else 0.
pub fn chrome_radius() -> i32 {
    if ml::on() {
        return 24;
    }
    chrome_tokens().map_or(0, |t| t.radius_small)
}

/// How the selected row of a list-like control is painted; make one per
/// paint ([`row_look`]).  Focused control: the accent with `on_accent`
/// text; unfocused: the faint accent tint with a 2 px accent bar at the
/// left.  Without the chrome: `clHighlight` / `clBtnFace`, as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLook {
    focused_fill: Color,
    focused_text: Color,
    idle_fill: Color,
    bar: Option<Color>,
}

/// The selected-row look for the control being painted.
pub fn row_look() -> RowLook {
    if ml::on() {
        // Material: the tonal container behind the selected row, in text color; no accent bar.
        return RowLook {
            focused_fill: ml::tonal(),
            focused_text: Color::WINDOW_TEXT,
            idle_fill: ml::tonal(),
            bar: None,
        };
    }
    match chrome_tokens() {
        Some(t) => RowLook {
            focused_fill: t.accent,
            focused_text: t.on_accent,
            idle_fill: t.accent_subtle,
            bar: Some(t.accent),
        },
        None => RowLook {
            focused_fill: Color::HIGHLIGHT,
            focused_text: Color::HIGHLIGHT_TEXT,
            idle_fill: Color::BTN_FACE,
            bar: None,
        },
    }
}

impl RowLook {
    /// The selection's background.
    pub fn fill(&self, focused: bool) -> Color {
        if focused {
            self.focused_fill
        } else {
            self.idle_fill
        }
    }
    /// The text on it: `normal` while the control is not focused.
    pub fn text(&self, focused: bool, normal: Color) -> Color {
        if focused { self.focused_text } else { normal }
    }
    /// The accent bar of an unfocused selection, at the left of `r`.
    pub fn bar(&self, c: &mut dyn Canvas, r: Rect, focused: bool) {
        if let (false, Some(b)) = (focused, self.bar) {
            c.fill_rect(
                Rect::new(r.left, r.top, (r.left + 2).min(r.right), r.bottom),
                b,
            );
        }
    }
    /// Fills the row `r` and, unfocused, draws the bar.
    pub fn paint(&self, c: &mut dyn Canvas, r: Rect, focused: bool) {
        c.fill_rect(r, self.fill(focused));
        self.bar(c, r, focused);
    }
    /// Whether this is the tokens' look.
    pub fn is_chrome(&self) -> bool {
        self.bar.is_some()
    }
}

/// `r` filled with rounded corners (`radius` 0: square; character cells:
/// square).
pub fn fill_round(c: &mut dyn Canvas, r: Rect, radius: i32, color: Color) {
    if radius <= 0
        || c.character_cell().is_some()
        || r.width() < 2 * radius
        || r.height() < 2 * radius
    {
        c.fill_rect(r, color);
        return;
    }
    let old = c.set_antialias(true);
    let rad = f64::from(radius);
    c.fill_path(
        &[round_rect_path(
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.right),
            f64::from(r.bottom),
            rad,
            rad,
        )],
        color,
        FillRule::NonZero,
    );
    c.set_antialias(old);
}

/// A 1 px outline inside `r` with rounded corners (square at `radius` 0).
pub fn stroke_round(c: &mut dyn Canvas, r: Rect, radius: i32, color: Color) {
    if radius <= 0
        || c.character_cell().is_some()
        || r.width() < 2 * radius
        || r.height() < 2 * radius
    {
        c.frame_rect(r, color);
        return;
    }
    let old = c.set_antialias(true);
    let rad = f64::from(radius);
    let (l, t, rr, b) = (
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
    );
    let ring = vec![
        round_rect_path(l, t, rr, b, rad, rad),
        round_rect_path(
            l + 1.0,
            t + 1.0,
            rr - 1.0,
            b - 1.0,
            (rad - 1.0).max(0.0),
            (rad - 1.0).max(0.0),
        ),
    ];
    c.fill_path(&ring, color, FillRule::EvenOdd);
    c.set_antialias(old);
}

// ---------------------------------------------------------------------------
// Hover fades
// ---------------------------------------------------------------------------

/// How long a hover color takes to fade in or out.
pub const HOVER_FADE_MS: u64 = 120;

/// Fades the hover color of the items of a control (tabs, buttons; a
/// control with one hot part uses item 0).  Time based: [`HoverFade::level`]
/// is computed when painting, the control only tells it which item is hot
/// ([`HoverFade::set_hot`]) and registers itself with [`animate`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverFade {
    hot: Option<i32>,
    /// The item that was hot before, fading out.
    prev: Option<i32>,
    /// Their levels when the change happened.
    hot_from: f64,
    prev_from: f64,
    /// When the fade began (`None`: no fade, levels are final).
    started: Option<Instant>,
}

impl HoverFade {
    pub fn new() -> Self {
        Self::default()
    }
    /// The item that is hot.
    pub fn hot(&self) -> Option<i32> {
        self.hot
    }
    /// Makes `hot` the hot item; `true` when it changed (the control
    /// repaints and calls [`animate`]).
    pub fn set_hot(&mut self, hot: Option<i32>) -> bool {
        if hot == self.hot {
            return false;
        }
        let now = Instant::now();
        let hot_from = hot.map_or(0.0, |h| self.level_at(h, now));
        let prev_from = self.hot.map_or(0.0, |h| self.level_at(h, now));
        self.prev = self.hot;
        self.prev_from = prev_from;
        self.hot = hot;
        self.hot_from = hot_from;
        self.started = animations_enabled().then_some(now);
        true
    }
    /// How hot `item` is now: 0 to 1.
    pub fn level(&self, item: i32) -> f64 {
        self.level_at(item, Instant::now())
    }
    fn level_at(&self, item: i32, now: Instant) -> f64 {
        let t = match self.started {
            None => 1.0,
            Some(s) => (now.saturating_duration_since(s).as_secs_f64() * 1000.0
                / HOVER_FADE_MS as f64)
                .clamp(0.0, 1.0),
        };
        // Ease out: fast at first, settling at the end.
        let e = 1.0 - (1.0 - t) * (1.0 - t);
        if Some(item) == self.hot {
            self.hot_from + (1.0 - self.hot_from) * e
        } else if Some(item) == self.prev {
            self.prev_from * (1.0 - e)
        } else {
            0.0
        }
    }
    /// Whether a fade is under way.
    pub fn running(&self) -> bool {
        self.until().is_some_and(|u| Instant::now() < u)
    }
    /// When the fade under way ends.
    pub fn until(&self) -> Option<Instant> {
        self.started
            .map(|s| s + Duration::from_millis(HOVER_FADE_MS))
    }
}

/// Makes `hot` the hot item of `fade` for the control `ctl`: when that
/// changes the control repaints, and keeps repainting while it fades.
/// Whether it changed.
pub fn set_hover(
    ctl: &mut crate::controls::ControlBase,
    fade: &mut HoverFade,
    hot: Option<i32>,
) -> bool {
    if !fade.set_hot(hot) {
        return false;
    }
    ctl.invalidate();
    animate(ctl.base.id(), fade);
    true
}

/// Keeps control `id` repainting from the idle cycle while `fade` runs.
pub fn animate(id: ComponentId, fade: &HoverFade) {
    if let Some(until) = fade.until() {
        repaint_until(id, until);
    }
}

/// Keeps control `id` repainting from the idle cycle until `until` (a
/// value that animates: a gauge's needle).
pub fn repaint_until(id: ComponentId, until: Instant) {
    if Instant::now() >= until {
        return;
    }
    FADES.with(|f| {
        let mut f = f.borrow_mut();
        match f.iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = e.1.max(until),
            None => f.push((id, until)),
        }
    });
}

/// Whether some control is fading (the application then waits for input
/// a short frame, not the idle interval).
pub fn animating() -> bool {
    FADES.with(|f| !f.borrow().is_empty())
}

/// From the idle cycle: repaints the fading controls; a fade that ended
/// gets its last frame and is dropped.
pub(crate) fn tick(app: &mut App) {
    let ids: Vec<ComponentId> = FADES.with(|f| {
        let mut f = f.borrow_mut();
        if f.is_empty() {
            return Vec::new();
        }
        let now = Instant::now();
        let ids = f.iter().map(|(i, _)| *i).collect();
        f.retain(|(_, u)| *u > now);
        ids
    });
    for id in ids {
        app.invalidate(id);
    }
}

/// The system colors high contrast paint code may use (everything else
/// is a color of the application's: data colors, a swatch).
pub const HC_COLORS: [SystemColor; 10] = [
    SystemColor::Window,
    SystemColor::WindowText,
    SystemColor::Highlight,
    SystemColor::HighlightText,
    SystemColor::BtnFace,
    SystemColor::BtnText,
    SystemColor::GrayText,
    SystemColor::HotLight,
    SystemColor::Accent,
    // A form's face (`clForm`: `clBtnFace` unless a style sets it).
    SystemColor::Form,
];

// ---------------------------------------------------------------------------
// The Material 3 look of the classic controls
// ---------------------------------------------------------------------------

/// The Material 3 look the drawn classic controls take when the active style
/// says `[design] Look = material` ([`on`]): colors from the painted control's
/// palette (the primary color is `clHighlight`, the surface `clForm`, containers
/// `clBtnFace`, outlines `clGrayText` / `clWindowFrame`), shapes and sizes in dp.
/// Everything here is a no-op free helper; a control asks [`on`] first and
/// paints its platform look otherwise, so the Windows, GTK and Qt looks stay.
pub mod ml {
    use super::mix;
    use crate::graphics::{Canvas, FillRule, Pen, PointF, stroke_outline};
    use crate::types::{Color, Rect, SystemColor};

    /// Whether the Material look is asked for ([`crate::styles::tokens::material_look`]).
    pub fn on() -> bool {
        crate::styles::tokens::material_look()
    }
    /// A touch-first host: 48 dp targets, no hover.
    pub fn touch() -> bool {
        crate::styles::tokens::touch()
    }
    /// The height of a row, a field or a button: 48 dp on touch, 40 with a pointer.
    pub fn row_h() -> i32 {
        if crate::styles::tokens::cell_rows() {
            24
        } else if touch() {
            48
        } else {
            40
        }
    }
    pub fn primary() -> Color {
        Color::HIGHLIGHT
    }
    pub fn on_primary() -> Color {
        Color::HIGHLIGHT_TEXT
    }
    pub fn surface() -> Color {
        Color::FORM
    }
    pub fn on_surface() -> Color {
        Color::WINDOW_TEXT
    }
    pub fn on_variant() -> Color {
        Color::GRAY_TEXT
    }
    /// The outline of fields and unchecked marks.
    pub fn outline() -> Color {
        Color::GRAY_TEXT
    }
    /// The quiet outline (cards, dividers).
    pub fn outline_variant() -> Color {
        Color::System(SystemColor::WindowFrame)
    }
    /// Containers (bars, headers, filled fields): `clBtnFace`.
    pub fn container() -> Color {
        Color::BTN_FACE
    }
    /// The tonal fill of selected and secondary things.
    pub fn tonal() -> Color {
        mix(surface(), primary(), 0.16)
    }
    pub fn error() -> Color {
        crate::styles::StyleManager::named_color("Error", Color::Rgb(0xB3, 0x26, 0x1E))
    }
    /// `base` with the state layer of `on`: 8 % hovered, 12 % pressed.
    pub fn state(base: Color, on: Color, hot: bool, down: bool) -> Color {
        mix(
            base,
            on,
            if down {
                0.12
            } else if hot {
                0.08
            } else {
                0.0
            },
        )
    }
    /// The color of disabled content: 38 % of `c` over `bg`.
    pub fn disabled(c: Color, bg: Color) -> Color {
        mix(bg, c, 0.38)
    }
    /// A UI font in dp (`px` is the pixel size, `medium` the weight).
    pub fn font(px: f32, medium: bool) -> crate::types::Font {
        crate::types::Font {
            name: if medium {
                "sans-serif-medium".into()
            } else {
                "default".into()
            },
            size: (px * 0.75).round() as i32,
            color: Color::DEFAULT,
            style: crate::types::EnumSet::empty(),
        }
    }

    /// The outline of a rounded rectangle, pixel-edge coordinates.
    pub fn rrect_pts(r: Rect, radius: f64) -> Vec<PointF> {
        let (l, t, rr, b) = (
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.right),
            f64::from(r.bottom),
        );
        let rad = radius.min((rr - l) / 2.0).min((b - t) / 2.0).max(0.0);
        let n = 10;
        let mut p = Vec::with_capacity(4 * (n + 1));
        for (cx, cy, start) in [
            (rr - rad, t + rad, -90.0f64),
            (rr - rad, b - rad, 0.0),
            (l + rad, b - rad, 90.0),
            (l + rad, t + rad, 180.0),
        ] {
            for i in 0..=n {
                let a = (start + 90.0 * i as f64 / n as f64).to_radians();
                p.push((cx + rad * a.cos(), cy + rad * a.sin()));
            }
        }
        p
    }
    /// A filled rounded rectangle, smooth edges.
    pub fn fill_rr(c: &mut dyn Canvas, r: Rect, radius: i32, color: Color) {
        if r.is_empty() {
            return;
        }
        let old = c.set_antialias(true);
        c.fill_path(&[rrect_pts(r, f64::from(radius))], color, FillRule::NonZero);
        c.set_antialias(old);
    }
    /// The outline of a rounded rectangle, `w` wide, inside `r`.
    pub fn ring_rr(c: &mut dyn Canvas, r: Rect, radius: i32, w: i32, color: Color) {
        if r.is_empty() {
            return;
        }
        let old = c.set_antialias(true);
        c.fill_path(
            &[
                rrect_pts(r, f64::from(radius)),
                rrect_pts(r.inflate(-w, -w), f64::from((radius - w).max(0))),
            ],
            color,
            FillRule::EvenOdd,
        );
        c.set_antialias(old);
    }
    /// A filled circle in `r` (smooth).
    pub fn fill_circle(c: &mut dyn Canvas, r: Rect, color: Color) {
        fill_rr(c, r, r.width().min(r.height()) / 2, color);
    }
    /// A circle outline `w` wide inside `r`.
    pub fn ring_circle(c: &mut dyn Canvas, r: Rect, w: i32, color: Color) {
        ring_rr(c, r, r.width().min(r.height()) / 2, w, color);
    }
    /// A polyline `w` wide with round caps, smooth.
    pub fn stroke(c: &mut dyn Canvas, pts: &[PointF], w: i32, color: Color) {
        let pen = Pen {
            color,
            width: w,
            ..Pen::default()
        };
        let old = c.set_antialias(true);
        c.fill_path(&stroke_outline(pts, false, &pen), color, FillRule::NonZero);
        c.set_antialias(old);
    }
    /// A check mark filling `r` (the mark's box), `w` wide.
    pub fn check_mark(c: &mut dyn Canvas, r: Rect, w: i32, color: Color) {
        let (x, y, s) = (
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.width().min(r.height())),
        );
        stroke(
            c,
            &[
                (x + s * 0.24, y + s * 0.53),
                (x + s * 0.43, y + s * 0.72),
                (x + s * 0.77, y + s * 0.30),
            ],
            w,
            color,
        );
    }
    /// A chevron pointing down (`up` false) or up, centered at `(cx, cy)`, `s` wide.
    pub fn chevron(c: &mut dyn Canvas, cx: i32, cy: i32, s: i32, up: bool, w: i32, color: Color) {
        let (cx, cy, h) = (f64::from(cx), f64::from(cy), f64::from(s) / 2.0);
        let d = if up { -1.0 } else { 1.0 };
        stroke(
            c,
            &[
                (cx - h, cy - d * h / 2.0),
                (cx, cy + d * h / 2.0),
                (cx + h, cy - d * h / 2.0),
            ],
            w,
            color,
        );
    }
    /// `r`'s frame: an outlined rounded card in the Material look (big enough rectangles), else the 1 px `color` frame.
    pub fn frame_or(c: &mut dyn Canvas, r: Rect, color: Color) {
        if on() && c.character_cell().is_none() && r.width() >= 24 && r.height() >= 24 {
            ring_rr(c, r, 12, 1, outline_variant());
        } else {
            c.frame_rect(r, color);
        }
    }
    /// The header of a collapsible category in the Material look: a tonal strip with the state layer (`level`, 0..1, the
    /// hover fade) and an expander chevron (up when `expanded`) centered in `chev`.  Returns the content color.
    pub fn category_header(
        c: &mut dyn Canvas,
        r: Rect,
        chev: Rect,
        expanded: bool,
        level: f64,
        enabled: bool,
    ) -> Color {
        let fill = mix(tonal(), on_surface(), 0.08 * level.clamp(0.0, 1.0));
        c.fill_rect(r, fill);
        let col = if enabled {
            on_surface()
        } else {
            disabled(on_surface(), fill)
        };
        chevron(
            c,
            chev.left + chev.width() / 2,
            chev.top + chev.height() / 2,
            10,
            expanded,
            2,
            col,
        );
        col
    }
    /// A chevron pointing left (`left`) or right, centered at `(cx, cy)`, `s` high.
    pub fn chevron_h(
        c: &mut dyn Canvas,
        cx: i32,
        cy: i32,
        s: i32,
        left: bool,
        w: i32,
        color: Color,
    ) {
        let (cx, cy, h) = (f64::from(cx), f64::from(cy), f64::from(s) / 2.0);
        let d = if left { -1.0 } else { 1.0 };
        stroke(
            c,
            &[
                (cx - d * h / 2.0, cy - h),
                (cx + d * h / 2.0, cy),
                (cx - d * h / 2.0, cy + h),
            ],
            w,
            color,
        );
    }
    /// A group box as an outlined card (12 dp corners) with its label on the top outline, in the primary color:
    /// `top` is where the card's outline starts (half the caption height).
    pub fn group_card(
        c: &mut dyn Canvas,
        w: i32,
        h: i32,
        caption_height: i32,
        text: &str,
        enabled: bool,
        bg: Color,
    ) {
        let frame = Rect::new(0, caption_height / 2, w, h);
        ring_rr(c, frame.inflate(-1, 0), 12, 1, outline_variant());
        if !text.is_empty() {
            let font = font(14.0, true);
            let tw = c.text_width(text, &font) + 8;
            let tr = Rect::new(12, 0, 12 + tw, caption_height.max(c.text_height(&font)));
            c.fill_rect(tr, bg);
            c.text_rect(
                tr,
                text,
                &font,
                if enabled {
                    primary()
                } else {
                    disabled(on_surface(), bg)
                },
                crate::types::Alignment::Center,
                crate::types::TextLayout::Center,
            );
        }
    }
    /// The outlined text field: `r` with the 4..8 dp corner, a 1 dp outline
    /// (`outline`; hovered: on-surface), 2 dp primary when focused, error when `invalid`.
    pub fn field(
        c: &mut dyn Canvas,
        r: Rect,
        enabled: bool,
        focused: bool,
        hot: bool,
        invalid: bool,
        bg: Color,
    ) {
        fill_rr(c, r, 8, bg);
        let (w, col) = if !enabled {
            (1, mix(bg, on_surface(), 0.12))
        } else if invalid {
            (if focused { 2 } else { 1 }, error())
        } else if focused {
            (2, primary())
        } else if hot {
            (1, on_surface())
        } else {
            (1, outline())
        };
        ring_rr(c, r, 8, w, col);
    }
}
