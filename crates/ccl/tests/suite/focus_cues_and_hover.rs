//! Focus rings, hover fades and high contrast of the controls CCL paints
//! itself (`ccl::visuals`): the ring shows only after keyboard
//! navigation, hover colors fade unless motion is reduced, disabled
//! controls are never hot, and high contrast paint uses system colors.
//!
//! `focus_polish_render` (ignored) draws every custom-drawn control in
//! every state at 192 DPI into contact sheets, for looking at:
//! `set CCL_FOCUS_PNG=<dir>` and
//! `cargo test -p ccl --test suite focus_polish_render -- --ignored`.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "buttongroup")]
use ccl::buttongroup::{ButtonGroup, CategoryButtons};
use ccl::buttons::{BitBtn, SpeedButton, ToggleBox};
#[cfg(feature = "colorbutton")]
use ccl::colorbutton::ColorButton;
use ccl::comctrls::TrackBar;
use ccl::controls::PaintInfo;
use ccl::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics};
use ccl::prelude::*;
#[cfg(feature = "tabbar")]
use ccl::tabbar::TabBar;
#[cfg(feature = "toggleswitch")]
use ccl::toggleswitch::{ToggleSwitch, ToggleSwitchState};
use ccl::visuals::{self, HoverFade};
use ccl::widgetset::NoGui;

// ---------------------------------------------------------------------------
// A canvas that records the colors of everything drawn
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Colors {
    used: Rc<RefCell<Vec<(String, Color)>>>,
    origin: Point,
    aa: bool,
}

impl Colors {
    fn note(&self, what: &str, c: Color) {
        self.used.borrow_mut().push((what.to_string(), c));
    }
}

impl TextMetrics for Colors {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 15)
    }
}

impl Canvas for Colors {
    fn fill_rect(&mut self, _r: Rect, color: Color) {
        self.note("fill", color);
    }
    fn frame_rect(&mut self, _r: Rect, color: Color) {
        self.note("frame", color);
    }
    fn line(&mut self, _a: Point, _b: Point, color: Color, _s: PenStyle) {
        self.note("line", color);
    }
    fn text_out(&mut self, _p: Point, _t: &str, _f: &Font, color: Color) {
        self.note("text", color);
    }
    fn fill_path(&mut self, _p: &[Vec<PointF>], color: Color, _r: FillRule) {
        self.note("path", color);
    }
    fn fill_ellipse(&mut self, _r: Rect, color: Color) {
        self.note("ellipse", color);
    }
    fn fill_polygon(&mut self, _p: &[Point], color: Color) {
        self.note("polygon", color);
    }
    fn set_antialias(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.aa, on)
    }
    fn set_clip(&mut self, _r: Option<Rect>) -> Option<Rect> {
        None
    }
    fn set_origin(&mut self, o: Point) -> Point {
        std::mem::replace(&mut self.origin, o)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// The colors control `id` paints with (`focused` / `enabled` as given).
fn paint_colors(app: &App, id: ComponentId, focused: bool) -> Vec<(String, Color)> {
    let mut c = Colors::default();
    let mut info = app.paint_info(id).unwrap();
    info.focused = focused;
    app.control(id).unwrap().paint_with_app(app, &mut c, &info);
    c.used.borrow().clone()
}

/// The colors a high contrast paint may use: the system colors of
/// `visuals::HC_COLORS` (and `clNone` for nothing).
fn hc_ok(c: Color) -> bool {
    match c {
        Color::System(s) => visuals::HC_COLORS.contains(&s) || c == Color::NONE,
        Color::Rgb(..) => false,
    }
}

/// A color of the application's (a swatch, a series): kept in high
/// contrast.
const DATA_COLOR: Color = Color::Rgb(220, 40, 40);

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    f
}

fn left(x: i32, y: i32) -> MouseArgs {
    MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y,
    }
}

fn hover(app: &mut App, id: ComponentId, x: i32, y: i32) {
    app.dispatch(id, Message::MouseEnter);
    app.dispatch(
        id,
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
}

// ---------------------------------------------------------------------------
// Keyboard cues: the ring after Tab, not after a click
// ---------------------------------------------------------------------------

/// A shown form with two toggle switches, the cues state of the text
/// widgetset hidden (as Windows starts a window activated by the mouse).
#[cfg(feature = "toggleswitch")]
fn cue_form() -> (App, ComponentId, ComponentId, ComponentId) {
    let mut ws = ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.keyboard_cues = Some(false);
    let mut app = App::new(Box::new(ws));
    let f = form(&mut app);
    let a = app.create_control::<ToggleSwitch>(Some(f.id()), f.id());
    app.control_mut(a)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 24);
    let b = app.create_control::<ToggleSwitch>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 50, 100, 24);
    app.show_form(f.id());
    app.sync();
    (app, f.id(), a.id(), b.id())
}

/// Whether control `id` paints a focus ring now (a pixel canvas, the
/// paint as the widgetset does it).
fn draws_ring(app: &App, id: ComponentId) -> bool {
    let ring = visuals::focus_ring_color();
    paint_colors(app, id, app.control(id).unwrap().ctl().focused())
        .iter()
        .any(|(w, c)| w == "path" && *c == ring)
}

#[cfg(feature = "toggleswitch")]
#[test]
fn focus_ring_shows_after_tab_not_after_a_click() {
    visuals::set_high_contrast_override(Some(false));
    let (mut app, f, a, b) = cue_form();
    assert!(
        !app.focus_cues_visible(f),
        "the widgetset starts with cues hidden"
    );
    // Focus from code (the form's first control): no ring yet.
    app.set_focus(a);
    assert!(app.control(a).unwrap().ctl().focused());
    assert!(
        !draws_ring(&app, a),
        "programmatic focus with cues hidden: no ring"
    );
    // A click on the second switch focuses it: no ring.
    app.mouse_down(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 60),
    );
    app.mouse_up(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 60),
    );
    assert_eq!(app.focused(), Some(b));
    assert!(!app.focus_cues_visible(f));
    assert!(!draws_ring(&app, b), "mouse focus: no ring");
    // Tab: the next control has the focus and the ring.
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    assert_eq!(app.focused(), Some(a));
    assert!(app.focus_cues_visible(f), "Tab shows the cues");
    assert!(draws_ring(&app, a), "keyboard focus: ring");
    // The widgetset was told (Windows: WM_CHANGEUISTATE).
    let ws = app
        .widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
        .unwrap();
    assert_eq!(ws.keyboard_cues, Some(true));
    // A click hides it again.
    app.mouse_down(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 60),
    );
    app.mouse_up(
        f,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 60),
    );
    assert!(
        !draws_ring(&app, b),
        "a click after Tab: no ring on the clicked control"
    );
    // Arrow keys and Alt show the cues too.
    app.key_down(VirtualKey(0x12), ShiftState::empty());
    assert!(app.focus_cues_visible(f), "Alt shows the cues");
    assert!(draws_ring(&app, b));
    visuals::set_high_contrast_override(None);
}

#[cfg(feature = "toggleswitch")]
#[test]
fn focus_cue_state_is_per_form_and_settable() {
    let (mut app, f, a, _) = cue_form();
    let g = form(&mut app);
    // Unknown on the widgetset (`None`): shown.
    app.widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
        .unwrap()
        .keyboard_cues = None;
    assert!(app.focus_cues_visible(g.id()));
    app.set_focus_cues_visible(f, false);
    assert!(!app.focus_cues_visible(f));
    assert!(
        app.focus_cues_visible(g.id()),
        "another form keeps its own state"
    );
    // A control's form is found from the control.
    assert!(!app.focus_cues_visible(a));
    app.set_focus_cues_visible(a, true);
    assert!(app.focus_cues_visible(f));
}

#[test]
fn focus_ring_helper_draws_only_for_visible_keyboard_focus() {
    visuals::set_high_contrast_override(Some(false));
    let info = |focused| PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused,
        client: Rect::new(0, 0, 80, 24),
    };
    let ring = |info: &PaintInfo| {
        let mut c = Colors::default();
        let drew = visuals::focus_ring(&mut c, info, Rect::new(0, 0, 80, 24), 4);
        let used = c.used.borrow().clone();
        (drew, used)
    };
    let before = visuals::set_focus_cues_for_paint(true);
    let (drew, used) = ring(&info(true));
    assert!(drew);
    assert!(
        used.iter().any(|(_, c)| *c == visuals::focus_ring_color()),
        "{used:?}"
    );
    assert!(!ring(&info(false)).0, "not focused: no ring");
    visuals::set_focus_cues_for_paint(false);
    assert!(!ring(&info(true)).0, "cues hidden: no ring");
    visuals::set_focus_cues_for_paint(before);
    // In high contrast the ring is the window text color, no accent.
    visuals::set_high_contrast_override(Some(true));
    assert_eq!(visuals::focus_ring_color(), Color::WINDOW_TEXT);
    visuals::set_high_contrast_override(None);
}

// ---------------------------------------------------------------------------
// Hover fades
// ---------------------------------------------------------------------------

#[test]
fn hover_fade_is_off_with_reduced_motion() {
    visuals::set_high_contrast_override(Some(false));
    // The system setting (briefly: other threads read it too).
    ccl::utils::set_reduced_motion(Some(true));
    let enabled = visuals::animations_enabled();
    let mut f = HoverFade::new();
    f.set_hot(Some(2));
    let (running, level) = (f.running(), f.level(2));
    ccl::utils::set_reduced_motion(None);
    assert!(!enabled && !running, "reduced motion: no fade");
    assert_eq!(level, 1.0, "at once fully hot");

    // This thread only, from here on.
    visuals::set_motion_override(Some(false));
    let mut f = HoverFade::new();
    assert!(f.set_hot(Some(2)));
    assert!(!f.running());
    assert_eq!(f.level(2), 1.0);
    assert!(f.set_hot(None));
    assert_eq!(f.level(2), 0.0, "and at once cold again");

    visuals::set_motion_override(Some(true));
    assert!(visuals::animations_enabled());
    let mut f = HoverFade::new();
    f.set_hot(Some(1));
    assert!(f.running(), "a fade runs");
    assert!(f.level(1) < 1.0, "not yet fully hot");
    assert!(f.until().is_some());
    assert!(!f.set_hot(Some(1)), "the same item: no change");
    // Moving on: the old item fades out from where it was.
    f.set_hot(Some(3));
    assert!(f.level(1) <= 1.0 && f.level(3) < 1.0);
    // High contrast: no blended colors, so no fade either.
    visuals::set_high_contrast_override(Some(true));
    let mut f = HoverFade::new();
    f.set_hot(Some(0));
    assert!(!f.running());
    assert_eq!(f.level(0), 1.0);
    visuals::set_motion_override(None);
    visuals::set_high_contrast_override(None);
}

#[cfg(feature = "toggleswitch")]
#[test]
fn hover_repaints_while_fading_then_stops() {
    visuals::set_high_contrast_override(Some(false));
    visuals::set_motion_override(Some(true));
    let mut app = pixel_app();
    let f = form(&mut app);
    let t = app.create_control::<ToggleSwitch>(Some(f.id()), f.id());
    app.control_mut(t)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 80, 20);
    assert!(!visuals::animating(), "nothing fades before");
    hover(&mut app, t.id(), 10, 10);
    assert!(
        visuals::animating(),
        "the fade registered for idle repaints"
    );
    std::thread::sleep(std::time::Duration::from_millis(
        visuals::HOVER_FADE_MS + 30,
    ));
    app.idle();
    assert!(!visuals::animating(), "done: nothing left to tick");
    // Without motion nothing registers at all.
    visuals::set_motion_override(Some(false));
    app.dispatch(t.id(), Message::MouseLeave);
    assert!(!visuals::animating());
    visuals::set_motion_override(None);
    visuals::set_high_contrast_override(None);
}

/// A disabled control never shows hover colors.
#[test]
fn disabled_controls_paint_no_hover() {
    visuals::set_high_contrast_override(Some(false));
    visuals::set_motion_override(Some(false));
    let hot_colors = [ccl::comctrls::hot_fill(), ccl::comctrls::hot_frame()];
    let mut app = pixel_app();
    let f = form(&mut app);
    let b = app.create_control::<BitBtn>(Some(f.id()), f.id());
    app[b].set_caption("Go");
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 80, 26);
    hover(&mut app, b.id(), 10, 10);
    let used = paint_colors(&app, b.id(), false);
    assert!(
        used.iter().any(|(_, c)| hot_colors.contains(c)),
        "enabled: hot ({used:?})"
    );
    app.control_mut(b).unwrap().ctl_mut().set_enabled(false);
    let used = paint_colors(&app, b.id(), false);
    assert!(
        !used.iter().any(|(_, c)| hot_colors.contains(c)),
        "disabled: not hot ({used:?})"
    );
    assert!(
        used.iter()
            .any(|(w, c)| w == "text" && *c == Color::GRAY_TEXT),
        "disabled text is gray"
    );
    #[cfg(feature = "tabbar")]
    {
        let tb = app.create_control::<TabBar>(Some(f.id()), f.id());
        app.control_mut(tb)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 40, 300, 24);
        app[tb].add_tab("One");
        app[tb].add_tab("Two");
        app[tb].set_tab_index(0);
        hover(&mut app, tb.id(), 70, 12);
        let hot = paint_colors(&app, tb.id(), false);
        assert!(
            hot.iter().any(|(_, c)| *c == ccl::comctrls::hot_fill()),
            "hot tab ({hot:?})"
        );
        app.control_mut(tb).unwrap().ctl_mut().set_enabled(false);
        let cold = paint_colors(&app, tb.id(), false);
        assert!(
            !cold.iter().any(|(_, c)| *c == ccl::comctrls::hot_fill()),
            "disabled tab bar: no hot tab"
        );
    }
    visuals::set_motion_override(None);
    visuals::set_high_contrast_override(None);
}

// ---------------------------------------------------------------------------
// High contrast: system colors only
// ---------------------------------------------------------------------------

#[test]
fn high_contrast_item_colors_use_system_colors() {
    visuals::set_high_contrast_override(Some(true));
    assert!(visuals::hc());
    for s in [
        visuals::ItemState {
            selected: true,
            enabled: true,
            ..Default::default()
        },
        visuals::ItemState {
            hot: 1.0,
            enabled: true,
            ..Default::default()
        },
        visuals::ItemState {
            hot: 0.3,
            enabled: true,
            ..Default::default()
        },
        visuals::ItemState {
            down: true,
            enabled: true,
            ..Default::default()
        },
        visuals::ItemState {
            hot: 1.0,
            enabled: false,
            ..Default::default()
        },
    ] {
        let c = visuals::item_colors(s, Color::BTN_FACE);
        assert!(
            hc_ok(c.fill) && hc_ok(c.text) && c.frame.is_none_or(hc_ok),
            "{s:?} -> {c:?}"
        );
    }
    let sel = visuals::item_colors(
        visuals::ItemState {
            selected: true,
            enabled: true,
            ..Default::default()
        },
        Color::BTN_FACE,
    );
    assert_eq!(
        (sel.fill, sel.text),
        (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
    );
    let hot = visuals::item_colors(
        visuals::ItemState {
            hot: 1.0,
            enabled: true,
            ..Default::default()
        },
        Color::BTN_FACE,
    );
    assert_eq!(hot.frame, Some(Color::HIGHLIGHT), "hot: a highlight frame");
    let off = visuals::item_colors(
        visuals::ItemState {
            hot: 1.0,
            enabled: false,
            ..Default::default()
        },
        Color::BTN_FACE,
    );
    assert_eq!(off.text, Color::GRAY_TEXT);
    // No mixes in high contrast.
    assert_eq!(
        visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.3),
        Color::WINDOW
    );
    assert_eq!(
        visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.7),
        Color::WINDOW_TEXT
    );
    assert_eq!(
        visuals::border_color(Color::Rgb(200, 200, 200)),
        Color::WINDOW_TEXT
    );
    assert!(
        hc_ok(ccl::comctrls::hot_fill())
            && hc_ok(ccl::comctrls::hot_frame())
            && hc_ok(ccl::comctrls::down_fill())
            && hc_ok(ccl::comctrls::down_frame())
            && hc_ok(ccl::comctrls::tab_fill())
    );
    visuals::set_high_contrast_override(Some(false));
    assert!(!visuals::hc());
    assert_ne!(
        visuals::mix(Color::WHITE, Color::BLACK, 0.5),
        Color::WHITE,
        "a real mix otherwise"
    );
    visuals::set_high_contrast_override(None);
}

/// Every custom-drawn control of the list, in every state, paints with
/// system colors only under high contrast.
#[test]
fn every_custom_painted_control_uses_system_colors_in_high_contrast() {
    visuals::set_high_contrast_override(Some(true));
    let mut app = pixel_app();
    let f = form(&mut app);
    for (name, make) in specs() {
        for state in ["normal", "hover", "pressed", "focused", "disabled"] {
            let (id, at) = make(&mut app, f.id());
            apply_state(&mut app, id, at, state);
            visuals::set_focus_cues_for_paint(true);
            let used = paint_colors(&app, id, state == "focused");
            // A color list's swatches are its data.
            let swatch = |w: &str| name == "ColorListBox" && w == "fill";
            let bad: Vec<_> = used
                .iter()
                .filter(|(w, c)| !hc_ok(*c) && *c != DATA_COLOR && !swatch(w))
                .collect();
            assert!(bad.is_empty(), "{name} {state}: non-system colors {bad:?}");
            app.destroy(id);
        }
    }
    visuals::set_high_contrast_override(None);
}

// ---------------------------------------------------------------------------
// The controls and their states (for the high contrast test and the
// rendering)
// ---------------------------------------------------------------------------

type Make = fn(&mut App, ComponentId) -> (ComponentId, Point);

fn place(app: &mut App, id: impl Into<ComponentId>, w: i32, h: i32) -> ComponentId {
    let id = id.into();
    app.control_mut(id)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, w, h);
    id
}

fn specs() -> Vec<(&'static str, Make)> {
    let mut v: Vec<(&'static str, Make)> = Vec::new();
    #[cfg(feature = "toggleswitch")]
    v.push(("ToggleSwitch off", |app, f| {
        let t = app.create_control::<ToggleSwitch>(Some(f), f);
        (place(app, t, 90, 20), Point::new(10, 10))
    }));
    #[cfg(feature = "toggleswitch")]
    v.push(("ToggleSwitch on", |app, f| {
        let t = app.create_control::<ToggleSwitch>(Some(f), f);
        app[t].set_state(ToggleSwitchState::On);
        (place(app, t, 90, 20), Point::new(10, 10))
    }));
    v.push(("SpeedButton", |app, f| {
        let b = app.create_control::<SpeedButton>(Some(f), f);
        app.control_mut(b).unwrap().ctl_mut().set_caption("Speed");
        (place(app, b, 80, 26), Point::new(10, 10))
    }));
    v.push(("SpeedButton flat", |app, f| {
        let b = app.create_control::<SpeedButton>(Some(f), f);
        app.control_mut(b).unwrap().ctl_mut().set_caption("Flat");
        app[b].set_flat(true);
        (place(app, b, 80, 26), Point::new(10, 10))
    }));
    v.push(("BitBtn", |app, f| {
        let b = app.create_control::<BitBtn>(Some(f), f);
        app[b].set_caption("Button");
        (place(app, b, 90, 28), Point::new(10, 10))
    }));
    v.push(("ToggleBox", |app, f| {
        let b = app.create_control::<ToggleBox>(Some(f), f);
        app[b].set_caption("Toggle");
        (place(app, b, 90, 28), Point::new(10, 10))
    }));
    #[cfg(feature = "colorbutton")]
    v.push(("ColorButton", |app, f| {
        let b = app.create_control::<ColorButton>(Some(f), f);
        app.control_mut(b).unwrap().ctl_mut().set_caption("Color");
        app[b].set_button_color(DATA_COLOR);
        (place(app, b, 100, 28), Point::new(10, 10))
    }));
    v.push(("TrackBar", |app, f| {
        let b = app.create_control::<TrackBar>(Some(f), f);
        (place(app, b, 150, 32), Point::new(20, 14))
    }));
    #[cfg(feature = "tabbar")]
    v.push(("TabBar", |app, f| {
        let t = app.create_control::<TabBar>(Some(f), f);
        for s in ["Main.rs", "Lib.rs", "Mod.rs"] {
            app[t].add_tab(s);
        }
        app[t].set_tab_index(0);
        (place(app, t, 250, 26), Point::new(100, 12))
    }));
    v.push(("TabControl", |app, f| {
        let t = app.create_control::<ccl::comctrls::TabControl>(Some(f), f);
        app.get_mut::<ccl::comctrls::TabControl>(t)
            .unwrap()
            .set_tabs(vec!["General".into(), "View".into()]);
        app.get_mut::<ccl::comctrls::TabControl>(t)
            .unwrap()
            .set_tab_index(0);
        (place(app, t, 190, 48), Point::new(90, 10))
    }));
    #[cfg(feature = "buttongroup")]
    v.push(("ButtonGroup", |app, f| {
        let g = app.create_control::<ButtonGroup>(Some(f), f);
        for s in ["Bold", "Italic", "Under"] {
            app[g].items_mut().push(ccl::buttongroup::GrpButtonItem {
                caption: s.into(),
                ..Default::default()
            });
        }
        app[g].set_button_width(56);
        app[g].set_button_height(26);
        let opts = ccl::buttongroup::GrpButtonOption::ShowCaptions;
        app[g].set_options(EnumSet::of(&[
            opts,
            ccl::buttongroup::GrpButtonOption::GroupStyle,
        ]));
        app[g].set_item_index(0);
        (place(app, g, 190, 30), Point::new(90, 12))
    }));
    #[cfg(feature = "buttongroup")]
    v.push(("CategoryButtons", |app, f| {
        let g = app.create_control::<CategoryButtons>(Some(f), f);
        app[g].set_categories(ccl::buttongroup::parse_categories(&[
            "Files".to_string(),
            "  Open".to_string(),
            "  Save".to_string(),
        ]));
        let id = place(app, g, 190, 82);
        // "Save" selected.
        app.dispatch(id, Message::MouseDown(left(40, 60)));
        app.dispatch(id, Message::MouseUp(left(40, 60)));
        (id, Point::new(40, 36))
    }));
    #[cfg(feature = "navpane")]
    v.push(("NavigationPane", |app, f| {
        let n = app.create_control::<ccl::navpane::NavigationPane>(Some(f), f);
        for cap in ["Mail", "Calendar", "Tasks"] {
            let p = app.create_control::<ccl::navpane::NavPanePage>(Some(f), n.id());
            app.control_mut(p).unwrap().ctl_mut().set_caption(cap);
        }
        let id = place(app, n, 180, 120);
        app.pump(1);
        app.get_mut::<ccl::navpane::NavigationPane>(id)
            .unwrap()
            .set_header_height(24);
        // The second page button, in client coordinates.
        let top = app
            .get::<ccl::navpane::NavigationPane>(id)
            .unwrap()
            .client_insets()
            .top;
        (id, Point::new(40, 120 - 28 - 14 - top))
    }));
    v.push(("HeaderControl", |app, f| {
        let h = app.create_control::<ccl::headerctrl::HeaderControl>(Some(f), f);
        app[h].add_section("Name", 90);
        app[h].add_section("Size", 70);
        (place(app, h, 180, 24), Point::new(120, 10))
    }));
    #[cfg(feature = "categorypanel")]
    v.push(("CategoryPanel", |app, f| {
        let c = app.create_control::<ccl::categorypanel::CategoryPanel>(Some(f), f);
        app[c].set_caption("Options");
        let id = place(app, c, 180, 48);
        (id, Point::new(40, -10))
    }));
    #[cfg(feature = "captionpanel")]
    v.push(("CaptionPanel", |app, f| {
        let c = app.create_control::<ccl::captionpanel::CaptionPanel>(Some(f), f);
        app[c].set_caption("Properties");
        (place(app, c, 180, 48), Point::new(40, 10))
    }));
    #[cfg(feature = "markuplabel")]
    v.push(("LinkLabel", |app, f| {
        let l = app.create_control::<ccl::markuplabel::LinkLabel>(Some(f), f);
        app[l].set_caption("See <a href=\"x:1\">help</a> or <a href=\"x:2\">docs</a>");
        let id = place(app, l, 180, 22);
        app.control_mut(id).unwrap().ctl_mut().set_tab_stop(true);
        (id, Point::new(42, 8))
    }));
    #[cfg(feature = "activityindicator")]
    v.push(("ActivityIndicator", |app, f| {
        let a = app.create_control::<ccl::activityindicator::ActivityIndicator>(Some(f), f);
        app[a].set_animate(true);
        (place(app, a, 32, 32), Point::new(10, 10))
    }));
    v.push(("ColorListBox", |app, f| {
        let c = app.create_control::<ccl::colorbox::ColorListBox>(Some(f), f);
        app[c].set_selected(Color::BLUE);
        (place(app, c, 150, 52), Point::new(40, 10))
    }));
    v
}

/// Puts a fresh control in `state`.
fn apply_state(app: &mut App, id: ComponentId, at: Point, state: &str) {
    match state {
        "hover" => hover(app, id, at.x, at.y),
        "pressed" => {
            hover(app, id, at.x, at.y);
            app.dispatch(id, Message::MouseDown(left(at.x, at.y)));
        }
        "disabled" => {
            hover(app, id, at.x, at.y);
            app.control_mut(id).unwrap().ctl_mut().set_enabled(false);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod render {
    use super::*;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    /// Paints `paint` on a `lw` x `lh` (logical) bitmap at `dpi`.
    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    /// Paints control `id` (and its children) at `at`, as focused or not.
    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point, focused: bool) {
        let Some(ctl) = app.control(id) else { return };
        let mut info = app.paint_info(id).unwrap();
        info.focused = focused;
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
        ctl.paint_with_app(app, c, &info);
        let co = ctl.client_origin();
        for ch in ctl.ctl().children().to_vec() {
            if let Some(cc) = app.control(ch)
                && cc.ctl().visible()
            {
                let cb = cc.ctl().bounds();
                c.set_origin(Point::default());
                paint_control(
                    app,
                    ch,
                    c,
                    Point::new(at.x + co.x + cb.left, at.y + co.y + cb.top),
                    false,
                );
            }
        }
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn focus_polish_render() {
    let Ok(dir) = std::env::var("CCL_FOCUS_PNG") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    visuals::set_motion_override(Some(false));
    let states = [
        "normal",
        "hover",
        "pressed",
        "focus (Tab)",
        "focus (mouse)",
        "disabled",
    ];
    let (cw, label_w, head_h) = (270, 130, 24);
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(crate::dashboard_grids::hc_black_style());
                assert!(app.set_style("HC Test Black"));
                visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let f = form(&mut app);
        let all = specs();
        for (part, chunk) in all.chunks(7).enumerate() {
            // Each row as tall as its control.
            let heights: Vec<i32> = chunk
                .iter()
                .map(|(_, make)| {
                    let (id, _) = make(&mut app, f.id());
                    let h = app.control(id).unwrap().ctl().height() + 18;
                    app.destroy(id);
                    h
                })
                .collect();
            let (lw, lh) = (
                label_w + cw * states.len() as i32,
                head_h + heights.iter().sum::<i32>(),
            );
            let img = render::render(lw, lh, 192, |c| {
                let font = Font::default();
                c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
                for (i, s) in states.iter().enumerate() {
                    c.text_out(
                        Point::new(label_w + i as i32 * cw + 8, 4),
                        s,
                        &font,
                        Color::WINDOW_TEXT,
                    );
                }
                for (row, (name, make)) in chunk.iter().enumerate() {
                    let y = head_h + heights[..row].iter().sum::<i32>();
                    c.text_out(Point::new(6, y + 8), name, &font, Color::WINDOW_TEXT);
                    for (col, state) in states.iter().enumerate() {
                        let (id, at) = make(&mut app, f.id());
                        let st = match *state {
                            "focus (Tab)" | "focus (mouse)" => "normal",
                            s => s,
                        };
                        apply_state(&mut app, id, at, st);
                        visuals::set_focus_cues_for_paint(*state != "focus (mouse)");
                        let focused = state.starts_with("focus");
                        render::paint_control(
                            &app,
                            id,
                            c,
                            Point::new(label_w + col as i32 * cw + 10, y + 8),
                            focused,
                        );
                        app.destroy(id);
                    }
                }
            });
            let path = format!("{dir}/focus-{theme}-{}.png", part + 1);
            std::fs::write(&path, img.save_png()).unwrap();
        }
    }
    visuals::set_focus_cues_for_paint(true);
    visuals::set_high_contrast_override(None);
    visuals::set_motion_override(None);
}
