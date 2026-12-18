//! Package E: buttons, labels, indicators and notifications.  The new
//! classes are behind features (`ext-indicators` is all):
//! `cargo test -p ccl --test suite --features ext-indicators indicators`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

#[cfg(feature = "activityindicator")]
use ccl::activityindicator::ActivityIndicator;
#[cfg(feature = "notifications")]
use ccl::balloonhint::BalloonHint;
use ccl::buttons::{BitBtn, SpeedButton};
#[cfg(feature = "colorbutton")]
use ccl::colorbutton::{ColorButton, ColorPaletteGrid, PALETTE_COLORS};
use ccl::comctrls::{
    PanelClickArgs, PositionToolTip, StatusPanelStyle, TrackBar, UpDown, UpDownAlignButton,
};
use ccl::controls::{NativeKind, PaintInfo};
use ccl::extctrls::{ProgressBarState, ProgressBarStyle};
use ccl::graphics::{Canvas, Image, PenStyle, TextMetrics};
#[cfg(feature = "markuplabel")]
use ccl::markuplabel::{LinkClickArgs, LinkLabel, MarkupLabel};
#[cfg(feature = "notifications")]
use ccl::notifier::{ALERT_GAP, AlertLocation, DesktopAlert, PopupNotifier, Stem, place_alert};
use ccl::prelude::*;
use ccl::stdctrls::{ButtonStyle, EllipsisPosition, StaticText};
#[cfg(feature = "toggleswitch")]
use ccl::toggleswitch::{ToggleSwitch, ToggleSwitchState};
use ccl::widgetset::NoGui;

/// A pixel canvas that records fills and images (the recording canvas is a
/// character grid, which skips images).
#[derive(Default)]
struct Pixels {
    ops: Vec<String>,
    origin: Point,
}

impl TextMetrics for Pixels {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 14)
    }
}

impl Canvas for Pixels {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.ops.push(format!("fill {r:?} {}", color.to_rfm()));
    }
    fn frame_rect(&mut self, _r: Rect, _color: Color) {}
    fn line(&mut self, _a: Point, _b: Point, _color: Color, _style: PenStyle) {}
    fn text_out(&mut self, p: Point, t: &str, _f: &Font, _c: Color) {
        self.ops.push(format!("text {p:?} {t}"));
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        self.ops.push(format!(
            "image {pos:?} {}x{} {:08X}",
            img.width,
            img.height,
            img.pixel(0, 0)
        ));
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

fn info(w: i32, h: i32) -> PaintInfo {
    PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, w, h),
    }
}

fn solid(argb: u32) -> Image {
    let mut img = Image::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            img.set_pixel(x, y, argb);
        }
    }
    img
}

/// Sets a control's name and bounds (whatever its fields' visibility).
fn place(app: &mut App, id: impl Into<ComponentId>, name: &str, r: Option<Rect>) {
    let id = id.into();
    let c = app.control_mut(id).unwrap().ctl_mut();
    if !name.is_empty() {
        c.set_name(name);
    }
    if let Some(r) = r {
        c.set_bounds(r.left, r.top, r.width(), r.height());
    }
}

/// Writes `form` and loads it into a fresh form; returns the text and the new form.
fn round_trip(app: &mut App, form: ComponentId) -> (String, ComponentId) {
    let text = ccl::rfm::write(app, form);
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}\n{text}", r.warnings);
    (text, f2.id())
}

// ---- ToggleSwitch -------------------------------------------------------------

#[cfg(feature = "toggleswitch")]
#[test]
fn toggle_switch_toggles_on_click_and_space_unless_read_only_and_streams() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<ToggleSwitch>(Some(f.id()), f.id());
    place(&mut app, t, "Switch1", Some(Rect::bounds(10, 10, 80, 20)));
    let changes = Rc::new(Cell::new(0));
    let c = changes.clone();
    app[t].on_change.set(move |_, _, _| c.set(c.get() + 1));
    app.click_at(f.id(), Point::new(15, 15));
    assert_eq!(app[t].state(), ToggleSwitchState::On);
    app.show_form(f.id());
    app.set_focus(t.id());
    app.key_down(VirtualKey::SPACE, ShiftState::empty());
    assert_eq!(app[t].state(), ToggleSwitchState::Off);
    assert_eq!(changes.get(), 2);
    app[t].set_read_only(true);
    app.click_at(f.id(), Point::new(15, 15));
    assert_eq!(
        app[t].state(),
        ToggleSwitchState::Off,
        "ReadOnly blocks clicks"
    );
    assert_eq!(changes.get(), 2);
    app[t].set_read_only(false);
    app[t].set_state(ToggleSwitchState::On);
    app[t].set_state_captions("Yes", "No");
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("State = tssOn") && text.contains("StateCaptions.CaptionOn = 'Yes'"),
        "{text}"
    );
    let t2 = app.find::<ToggleSwitch>(f2, "Switch1").unwrap();
    assert!(app[t2].is_on());
    assert_eq!(app[t2].state_captions().caption_off, "No");
}

// ---- Button ---------------------------------------------------------------------

#[test]
fn button_with_an_image_is_drawn_by_ccl_and_picks_the_state_image() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let il = app.create_named::<ImageList>(Some(f.id()), "Images1");
    app[il].add(solid(0xFF11_2233));
    app[il].add(solid(0xFF44_5566));
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app[b].set_caption("Save");
    assert_eq!(app[b].native_kind(), NativeKind::Button);
    app[b].set_images(Some(il.id()));
    app[b].set_image_index(0);
    app[b].set_hot_image_index(1);
    assert_eq!(app[b].native_kind(), NativeKind::Custom);
    let mut c = Pixels::default();
    app[b].paint_with_app(&app, &mut c, &info(75, 25));
    assert!(
        c.ops
            .iter()
            .any(|o| o.starts_with("image") && o.ends_with("FF112233")),
        "{:?}",
        c.ops
    );
    assert!(c.ops.iter().any(|o| o.contains("Save")));
    // Hot: the hot image.
    app.dispatch(b.id(), Message::MouseEnter);
    let mut c = Pixels::default();
    app[b].paint_with_app(&app, &mut c, &info(75, 25));
    assert!(
        c.ops
            .iter()
            .any(|o| o.starts_with("image") && o.ends_with("FF445566")),
        "{:?}",
        c.ops
    );
}

#[test]
fn split_button_arrow_opens_the_drop_down_menu() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create_named::<PopupMenu>(Some(f.id()), "Menu1");
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app[b].ctl.set_bounds(10, 10, 100, 25);
    app[b].set_style(ButtonStyle::SplitButton);
    app[b].set_drop_down_menu(Some(menu.id()));
    let (clicks, drops) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (c, d) = (clicks.clone(), drops.clone());
    app[b].ctl.on_click.set(move |_, _, _| c.set(c.get() + 1));
    app[b]
        .on_drop_down_click
        .set(move |_, _, _| d.set(d.get() + 1));
    app.widgetset_as::<NoGui>().unwrap().take_log();
    // The arrow part (the right 16 pixels).
    app.click_at(f.id(), Point::new(105, 20));
    assert_eq!((clicks.get(), drops.get()), (0, 1));
    let log = app.widgetset_as::<NoGui>().unwrap().take_log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("popup Menu1") && l.contains("y: 35")),
        "{log:?}"
    );
    // The main part clicks.
    app.click_at(f.id(), Point::new(30, 20));
    assert_eq!((clicks.get(), drops.get()), (1, 1));
}

#[test]
fn button_properties_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    place(&mut app, b, "Button1", None);
    app[b].set_style(ButtonStyle::CommandLink);
    app[b].set_command_link_hint("Opens the file");
    app[b].set_word_wrap(true);
    app[b].set_image_alignment(ccl::stdctrls::ImageAlignment::Top);
    app[b].set_image_margins(ccl::stdctrls::ImageMargins {
        left: 2,
        top: 3,
        right: 0,
        bottom: 0,
    });
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Style = bsCommandLink") && text.contains("ImageMargins.Top = 3"),
        "{text}"
    );
    let b2 = app.find::<Button>(f2, "Button1").unwrap();
    assert_eq!(app[b2].command_link_hint(), "Opens the file");
    assert!(app[b2].word_wrap());
    assert_eq!(app[b2].image_margins().left, 2);
}

#[test]
fn speed_button_glyph_frames_and_arrow_menu() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let sb = app.create_control::<SpeedButton>(Some(f.id()), f.id());
    place(
        &mut app,
        sb,
        "SpeedButton1",
        Some(Rect::bounds(0, 0, 40, 22)),
    );
    // A 2-frame strip: up (red) and disabled (gray).
    let mut strip = Image::new(32, 16);
    for y in 0..16 {
        for x in 0..32 {
            strip.set_pixel(x, y, if x < 16 { 0xFFFF_0000 } else { 0xFF80_8080 });
        }
    }
    app[sb].glyph_mut().glyph = Some(strip);
    app[sb].glyph_mut().num_glyphs = 2;
    let mut c = Pixels::default();
    app[sb].paint_with_app(&app, &mut c, &info(40, 22));
    assert!(
        c.ops
            .iter()
            .any(|o| o.starts_with("image") && o.contains("16x16 FFFF0000")),
        "{:?}",
        c.ops
    );
    let mut c = Pixels::default();
    app[sb].paint_with_app(
        &app,
        &mut c,
        &PaintInfo {
            enabled: false,
            ..info(40, 22)
        },
    );
    assert!(
        c.ops
            .iter()
            .any(|o| o.starts_with("image") && o.contains("FF808080")),
        "{:?}",
        c.ops
    );
    // The glyph streams as picture data.
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("NumGlyphs = 2") && text.contains("Glyph.Data"),
        "{text}"
    );
    let sb2 = app.find::<SpeedButton>(f2, "SpeedButton1").unwrap();
    assert_eq!(app[sb2].glyph().glyph.as_ref().map(|g| g.width), Some(32));
    // TJvArrowButton: a menu from an arrow at the right.
    let menu = app.create_named::<PopupMenu>(Some(f.id()), "Menu1");
    app[sb].set_drop_down_menu(Some(menu.id()));
    app.widgetset_as::<NoGui>().unwrap().take_log();
    app.click_at(f.id(), Point::new(35, 10));
    assert!(
        app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .iter()
            .any(|l| l.starts_with("popup Menu1"))
    );
}

#[test]
fn bit_btn_margin_puts_the_glyph_at_the_edge() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<BitBtn>(Some(f.id()), f.id());
    app[b].glyph_mut().glyph = Some(solid(0xFF00_FF00));
    app[b].glyph_mut().margin = 5;
    let mut c = Pixels::default();
    app[b].paint_with_app(&app, &mut c, &info(75, 30));
    assert!(
        c.ops.iter().any(|o| o.starts_with("image Point { x: 5,")),
        "{:?}",
        c.ops
    );
}

// ---- Labels ----------------------------------------------------------------------

#[cfg(feature = "markuplabel")]
#[test]
fn markup_label_hit_tests_a_link_and_fires_on_link_click() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let l = app.create_control::<MarkupLabel>(Some(f.id()), f.id());
    app[l].ctl.set_auto_size(false);
    app[l].ctl.set_bounds(0, 0, 300, 20);
    // Monospace 8 px: "Read the " is 9 cells, the link 4.
    app[l].set_caption("Read the <a href=\"https://x.org\">docs</a> or <b>not</b>");
    let got: Rc<RefCell<Vec<String>>> = Rc::default();
    let g = got.clone();
    app[l]
        .on_link_click
        .set(move |_, _, a: &mut LinkClickArgs| g.borrow_mut().push(a.link.clone()));
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    app[l].ctl.on_click.set(move |_, _, _| c.set(c.get() + 1));
    let m = app.metrics();
    assert_eq!(app[l].link_at(m, Point::new(9 * 8 + 4, 5)), Some(0));
    assert_eq!(app[l].link_at(m, Point::new(4, 5)), None);
    app.click_at(f.id(), Point::new(9 * 8 + 4, 5));
    assert_eq!(*got.borrow(), ["https://x.org"]);
    assert_eq!(clicks.get(), 0, "a link click is not OnClick");
    app.click_at(f.id(), Point::new(4, 5));
    assert_eq!(clicks.get(), 1);
    assert_eq!(app[l].plain_text(), "Read the docs or not");
}

#[cfg(feature = "markuplabel")]
#[test]
fn link_label_streams_under_its_vcl_name() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let l = app.create_control::<LinkLabel>(Some(f.id()), f.id());
    place(&mut app, l, "LinkLabel1", None);
    app[l].set_caption("<a>Home</a>");
    app[l].set_link_color(Color::RED);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("object LinkLabel1: LinkLabel") && text.contains("LinkColor = clRed"),
        "{text}"
    );
    let l2 = app.find::<LinkLabel>(f2, "LinkLabel1").unwrap();
    assert_eq!(app[l2].markup().links, ["Home"]);
}

#[test]
fn label_ellipsis_and_static_text_layout() {
    let m = ccl::graphics::MonospaceMetrics {
        cell: Size::new(8, 16),
    };
    let font = Font::default();
    let e = |s: &str, w: i32, p| ccl::stdctrls::ellipsize(&m, s, w, &font, p);
    assert_eq!(
        e("Hello world again", 80, EllipsisPosition::EndEllipsis),
        "Hello w..."
    );
    assert_eq!(
        e("Hello world again", 80, EllipsisPosition::WordEllipsis),
        "Hello..."
    );
    assert_eq!(
        e(
            "C:\\dir\\sub\\file.txt",
            120,
            EllipsisPosition::PathEllipsis
        ),
        "C:\\...\\file.txt"
    );
    assert_eq!(e("short", 80, EllipsisPosition::EndEllipsis), "short");
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let l = app.create_control::<Label>(Some(f.id()), f.id());
    place(&mut app, l, "Label1", None);
    app[l].set_ellipsis_position(EllipsisPosition::EndEllipsis);
    app[l].set_hot_track(true);
    let s = app.create_control::<StaticText>(Some(f.id()), f.id());
    place(&mut app, s, "StaticText1", None);
    app[s].set_transparent(true);
    app[s].set_layout(TextLayout::Center);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("EllipsisPosition = epEndEllipsis") && text.contains("HotTrack = True"),
        "{text}"
    );
    let s2 = app.find::<StaticText>(f2, "StaticText1").unwrap();
    assert!(app[s2].transparent());
    assert_eq!(app[s2].layout(), TextLayout::Center);
}

#[test]
fn check_box_values_alignment_and_linked_controls() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    place(&mut app, e, "Edit1", None);
    let cb = app.create_control::<CheckBox>(Some(f.id()), f.id());
    place(&mut app, cb, "CheckBox1", None);
    app[cb].set_value_checked("Y;Yes");
    app[cb].set_value_unchecked("N");
    app[cb].set_alignment(Alignment::LeftJustify);
    app[cb].set_linked_controls(vec!["Edit1".into()]);
    app.idle();
    assert!(
        !app.control(e.id()).unwrap().ctl().enabled(),
        "unchecked: linked controls disabled"
    );
    app.click(cb.id());
    app.idle();
    assert!(app.control(e.id()).unwrap().ctl().enabled());
    assert_eq!(app[cb].data_value().as_deref(), Some("Y"));
    app[cb].set_data_value("yes");
    assert!(app[cb].checked());
    app[cb].set_data_value("N");
    assert!(!app[cb].checked());
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Alignment = taLeftJustify") && text.contains("ValueChecked = 'Y;Yes'"),
        "{text}"
    );
    let cb2 = app.find::<CheckBox>(f2, "CheckBox1").unwrap();
    assert_eq!(app[cb2].linked_controls().to_vec(), ["Edit1"]);
}

// ---- ProgressBar -----------------------------------------------------------------

#[test]
fn progress_bar_marquee_advances_and_step_it_wraps() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f.id());
    let p = app.create_control::<ProgressBar>(Some(f.id()), f.id());
    place(&mut app, p, "ProgressBar1", None);
    app[p].set_position(95);
    app[p].step_it();
    assert_eq!(app[p].position(), 4, "past Max it starts over from Min");
    app[p].set_position(80);
    app[p].step_it();
    assert_eq!(app[p].position(), 90);
    app[p].step_by(50);
    assert_eq!(app[p].position(), 100, "StepBy clamps");
    app[p].set_style(ProgressBarStyle::Marquee);
    app[p].set_marquee_interval(1);
    let start = app[p].marquee_position();
    for _ in 0..4 {
        app.idle();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_ne!(
        app[p].marquee_position(),
        start,
        "the marquee moves on idle"
    );
    app[p].set_state(ProgressBarState::Paused);
    let at = app[p].marquee_position();
    std::thread::sleep(Duration::from_millis(5));
    app.idle();
    assert_eq!(app[p].marquee_position(), at, "paused");
    assert_eq!(
        app[p].native_kind(),
        NativeKind::Custom,
        "a marquee is drawn by CCL"
    );
    let plain = app.create_control::<ProgressBar>(Some(f.id()), f.id());
    assert_eq!(app[plain].native_kind(), NativeKind::ProgressBar);
    app[plain].set_bar_show_text(true);
    assert_eq!(app[plain].native_kind(), NativeKind::Custom);
    app[p].set_bar_show_text(true);
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Style = pbstMarquee")
            && text.contains("State = pbsPaused")
            && text.contains("BarShowText = True"),
        "{text}"
    );
    let p2 = app.find::<ProgressBar>(f2, "ProgressBar1").unwrap();
    assert_eq!(app[p2].style(), ProgressBarStyle::Marquee);
}

#[cfg(feature = "activityindicator")]
#[test]
fn activity_indicator_turns_while_animating() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f.id());
    let a = app.create_control::<ActivityIndicator>(Some(f.id()), f.id());
    app[a].set_frame_delay(1);
    app.idle();
    assert_eq!(app[a].frame(), 0, "not animating");
    app[a].set_animate(true);
    for _ in 0..4 {
        app.idle();
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(app[a].frame() > 0);
    app[a].set_indicator_size(ccl::activityindicator::ActivityIndicatorSize::Large);
    assert_eq!(app[a].ctl.width(), 48);
}

// ---- TrackBar / UpDown -----------------------------------------------------------

#[test]
fn track_bar_selection_streams_and_up_down_attaches() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<TrackBar>(Some(f.id()), f.id());
    place(&mut app, t, "TrackBar1", Some(Rect::bounds(0, 0, 120, 30)));
    app[t].set_sel_start(2);
    app[t].set_sel_end(6);
    app[t].set_position_tool_tip(PositionToolTip::Top);
    app[t].set_thumb_length(16);
    assert!(app[t].sel_range_pixels().is_some());
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("SelStart = 2")
            && text.contains("SelEnd = 6")
            && text.contains("PositionToolTip = ptTop"),
        "{text}"
    );
    let t2 = app.find::<TrackBar>(f2, "TrackBar1").unwrap();
    assert_eq!(
        (
            app[t2].sel_start(),
            app[t2].sel_end(),
            app[t2].thumb_length()
        ),
        (2, 6, 16)
    );

    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    place(&mut app, e, "", Some(Rect::bounds(10, 40, 80, 23)));
    let u = app.create_control::<UpDown>(Some(f.id()), f.id());
    app[u].set_associate(Some(e.id()));
    app.idle();
    assert_eq!(
        app.control(u.id()).unwrap().ctl().bounds(),
        Rect::bounds(90, 40, 17, 23)
    );
    app[u].set_align_button(UpDownAlignButton::Left);
    app.idle();
    assert_eq!(app.control(u.id()).unwrap().ctl().bounds().left, 10 - 17);
}

// ---- StatusBar / ToolBar ---------------------------------------------------------

#[test]
fn status_bar_panels_click_and_owner_draw() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app[f].form.ctl.set_bounds(0, 0, 400, 300);
    let sb = app.create_control::<StatusBar>(Some(f.id()), f.id());
    app[sb].ctl.set_align(Align::None);
    app[sb].ctl.set_bounds(0, 200, 300, 23);
    app[sb].add_panel(100);
    let i = app[sb].add_panel(100);
    app[sb].panels_mut().get_mut(i).unwrap().style = StatusPanelStyle::OwnerDraw;
    assert_eq!(app[sb].panel_at(150), Some(1));
    assert_eq!(app[sb].panel_at(50), Some(0));
    let got = Rc::new(Cell::new(usize::MAX));
    let g = got.clone();
    app[sb]
        .on_panel_click
        .set(move |_, _, a: &mut PanelClickArgs| g.set(a.index));
    app.click_at(f.id(), Point::new(150, 210));
    assert_eq!(got.get(), 1);
    let drawn: Rc<RefCell<Vec<i32>>> = Rc::default();
    let d = drawn.clone();
    app[sb]
        .on_draw_panel
        .set(move |_, _, c: &mut dyn Canvas, a: &mut DrawItemArgs| {
            c.fill_rect(a.rect, Color::RED);
            d.borrow_mut().push(a.index);
        });
    let mut c = Pixels::default();
    app[sb].paint_with_app(&app, &mut c, &info(300, 23));
    assert_eq!(*drawn.borrow(), [1]);
}

#[test]
fn tool_button_drop_down_width_on_a_character_canvas() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tb = app.create_control::<ToolBar>(Some(f.id()), f.id());
    app[tb].ctl.set_align(Align::None);
    app[tb].ctl.set_bounds(0, 0, 100, 26);
    let b1 = app.create_control::<ToolButton>(Some(f.id()), tb.id());
    app[b1].set_style(ToolButtonStyle::DropDown);
    ToolBar::arrange_of(&mut app, tb.id());
    assert_eq!(app[b1].ctl.width(), 28);
}

#[test]
fn tool_button_drop_down_wrap_and_overflow_chevron() {
    // Pixel metrics; the character-cell width is checked below.
    let mut app = App::new(Box::new(NoGui::pixel()));
    let f = app.create_form::<Form>();
    let tb = app.create_control::<ToolBar>(Some(f.id()), f.id());
    app[tb].ctl.set_align(Align::None);
    app[tb].ctl.set_bounds(0, 0, 100, 26);
    let menu = app.create_named::<PopupMenu>(Some(f.id()), "Menu1");
    let b1 = app.create_control::<ToolButton>(Some(f.id()), tb.id());
    app[b1].set_style(ToolButtonStyle::DropDown);
    app[b1].set_drop_down_menu(Some(menu.id()));
    let arrows = Rc::new(Cell::new(0));
    let a = arrows.clone();
    app[b1]
        .on_arrow_click
        .set(move |_, _, _| a.set(a.get() + 1));
    ToolBar::arrange_of(&mut app, tb.id());
    let w = app[b1].ctl.width();
    assert_eq!(w, 23 + 12);
    app.widgetset_as::<NoGui>().unwrap().take_log();
    app.click_at(f.id(), Point::new(w - 4, 10));
    assert_eq!(arrows.get(), 1);
    assert!(
        app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .iter()
            .any(|l| l.starts_with("popup Menu1"))
    );
    // Wrap starts a new row.
    app[b1].set_wrap(true);
    let b2 = app.create_control::<ToolButton>(Some(f.id()), tb.id());
    ToolBar::arrange_of(&mut app, tb.id());
    assert!(app[b2].ctl.top() > app[b1].ctl.top());
    // A bar that does not wrap hides what does not fit behind a chevron.
    app[b1].set_wrap(false);
    app[tb].set_wrapable(false);
    for _ in 0..4 {
        app.create_control::<ToolButton>(Some(f.id()), tb.id());
    }
    ToolBar::arrange_of(&mut app, tb.id());
    let hidden = app[tb].hidden_buttons().len();
    assert!(hidden > 0 && app[tb].chevron_rect().is_some());
    app.widgetset_as::<NoGui>().unwrap().take_log();
    app.click_at(f.id(), Point::new(95, 10));
    assert!(
        app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .iter()
            .any(|l| l.starts_with("popup")),
        "the chevron menu"
    );
}

/// A tool bar made before its form shows (loaded, or built in code, with no
/// layout pass yet) arranges its buttons in the width its alignment will
/// give it: one row, nothing hidden, and nothing of that written back.
#[test]
fn toolbar_loaded_before_layout_fits_one_row_and_chevrons_overflow_without_changing_visible() {
    let mut buttons = String::new();
    for i in 0..8 {
        buttons.push_str(&format!(
            "    object Tool{i}: ToolButton\n      Caption = 'Button {i}'\n    end\n"
        ));
    }
    for wrapable in [true, false] {
        let rfm = format!(
            "object F: Form\n  ClientWidth = 900\n  ClientHeight = 500\n  object Bar: ToolBar\n    ShowCaptions = True\n    List = True\n    Wrapable = {}\n{buttons}  end\nend\n",
            if wrapable { "True" } else { "False" }
        );
        let mut app = App::headless();
        let form = ccl::rfm::load(&mut app, &rfm).unwrap().root.unwrap();
        let bar = app.find::<ToolBar>(form, "Bar").unwrap();
        assert!(
            app[bar].hidden_buttons().is_empty(),
            "wrapable {wrapable}: {:?}",
            app[bar].hidden_buttons()
        );
        let tools: Vec<ComponentId> = app[bar].ctl.children().to_vec();
        assert_eq!(tools.len(), 8);
        for t in &tools {
            let b = app.control(*t).unwrap().ctl();
            assert!(
                b.visible() && b.top() == 2,
                "wrapable {wrapable}: one row, all shown: {:?}",
                b.bounds()
            );
        }
        let row = app[bar].ctl.height();
        assert!(row < 2 * app[bar].button_height, "one row: {row}");
        let text = ccl::rfm::write(&app, form);
        assert!(!text.contains("Visible = False"), "{text}");
        // Laid out at its real width, it stays so.
        app.sync();
        assert_eq!(app[bar].ctl.height(), row);
        assert!(app[bar].hidden_buttons().is_empty());
        // Too narrow a form: a bar that does not wrap moves the rest behind
        // its chevron, and leaves their `Visible` alone.
        app.control_mut(form).unwrap().ctl_mut().set_size(300, 500);
        app.sync();
        if !wrapable {
            let hidden = app[bar].hidden_buttons().to_vec();
            assert!(!hidden.is_empty());
            for h in hidden {
                let b = app.control(h).unwrap().ctl();
                assert!(
                    b.visible() && b.left() >= app[bar].client_width(),
                    "{:?}",
                    b.bounds()
                );
            }
            assert!(!ccl::rfm::write(&app, form).contains("Visible = False"));
        } else {
            assert!(app[bar].ctl.height() > row, "wraps");
        }
    }
}

// ---- ColorButton -----------------------------------------------------------------

#[cfg(feature = "colorbutton")]
#[test]
fn color_button_palette_picks_a_colour() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<ColorButton>(Some(f.id()), f.id());
    app[b].ctl.set_bounds(0, 0, 60, 25);
    app[b].set_drop_down_palette(true);
    let changed = Rc::new(Cell::new(0));
    let c = changed.clone();
    app[b]
        .on_color_changed
        .set(move |_, _, _| c.set(c.get() + 1));
    app.click_at(f.id(), Point::new(10, 10));
    let pal = app[b].palette_window().expect("the palette is open");
    let grid = app.control(pal).unwrap().ctl().children()[0];
    assert!(app.get::<ColorPaletteGrid>(grid).is_some());
    // The third cell of the first row.
    app.click_at(pal, Point::new(4 + 2 * 18 + 9, 4 + 9));
    assert_eq!(app[b].button_color(), PALETTE_COLORS[2]);
    assert_eq!(changed.get(), 1);
    assert!(app[b].palette_window().is_none());
    // Without the palette, the color dialog (the headless one cancels).
    app[b].set_drop_down_palette(false);
    app.click_at(f.id(), Point::new(10, 10));
    assert_eq!(changed.get(), 1);
}

// ---- Notifications ---------------------------------------------------------------

#[cfg(feature = "notifications")]
#[test]
fn desktop_alerts_stack_without_overlapping_and_close_after_their_time() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a1 = app.create_named::<DesktopAlert>(Some(f.id()), "Alert1");
    let a2 = app.create_named::<DesktopAlert>(Some(f.id()), "Alert2");
    for a in [a1, a2] {
        app[a].set_header_text("Backup");
        app[a].set_message_text("3 files copied");
    }
    app[a1].set_display_duration(1);
    app[a2].set_display_duration(0);
    let closed = Rc::new(Cell::new(0));
    let c = closed.clone();
    app[a1].on_close.set(move |_, _, _| c.set(c.get() + 1));
    app.with_taken_as::<DesktopAlert, _>(a1, |app, a| a.execute(app));
    app.with_taken_as::<DesktopAlert, _>(a2, |app, a| a.execute(app));
    let r1 = app
        .control(app[a1].window().unwrap())
        .unwrap()
        .ctl()
        .bounds();
    let r2 = app
        .control(app[a2].window().unwrap())
        .unwrap()
        .ctl()
        .bounds();
    assert!(r1.intersect(&r2).is_empty(), "{r1:?} {r2:?}");
    let work = app.work_areas()[0];
    assert_eq!(
        (r1.right, r1.bottom),
        (work.right - ALERT_GAP, work.bottom - ALERT_GAP),
        "bottom right corner"
    );
    assert_eq!(r2.bottom, r1.top - ALERT_GAP, "stacked above");
    std::thread::sleep(Duration::from_millis(5));
    app.idle();
    assert!(!app[a1].showing());
    assert_eq!(closed.get(), 1);
    assert!(app[a2].showing(), "DisplayDuration 0 stays");
    // The close box closes it.
    let w = app[a2].window().unwrap();
    let cw = app.control(w).unwrap().ctl().width();
    app.click_at(w, Point::new(cw - 12, 12));
    assert!(!app[a2].showing());
    app.idle();
    assert!(!app.exists(w), "the window is freed");
}

#[cfg(feature = "notifications")]
#[test]
fn alert_placement_moves_away_from_the_corner() {
    let work = Rect::new(0, 0, 1000, 800);
    let size = Size::new(300, 80);
    let first = place_alert(work, size, AlertLocation::TopLeft, &[]);
    assert_eq!(first, Rect::bounds(ALERT_GAP, ALERT_GAP, 300, 80));
    let second = place_alert(work, size, AlertLocation::TopLeft, &[first]);
    assert_eq!(second.top, first.bottom + ALERT_GAP);
}

#[cfg(feature = "notifications")]
#[test]
fn alert_buttons_fire_on_button_click() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create_named::<DesktopAlert>(Some(f.id()), "Alert1");
    app[a].set_message_text("Update ready");
    app[a].buttons_mut().add("Later");
    app[a].buttons_mut().add("Install");
    let got = Rc::new(RefCell::new(String::new()));
    let g = got.clone();
    app[a]
        .on_button_click
        .set(move |_, _, args: &mut ccl::notifier::AlertButtonArgs| {
            *g.borrow_mut() = args.caption.clone()
        });
    app.with_taken_as::<DesktopAlert, _>(a, |app, x| x.execute(app));
    let w = app[a].window().unwrap();
    let win = ccl::notifier::window_of(&app, w).unwrap();
    let l = win
        .content()
        .layout(app.metrics(), &Font::default(), win.ctl.width());
    let r = l.buttons[1];
    app.click_at(w, Point::new(r.left + 2, r.top + 2));
    assert_eq!(*got.borrow(), "Install");
    assert!(!app[a].showing());
}

#[cfg(feature = "notifications")]
#[test]
fn balloon_hint_points_at_its_control() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app[f].form.ctl.set_bounds(100, 100, 400, 300);
    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    place(&mut app, e, "", Some(Rect::bounds(20, 30, 120, 24)));
    let bh = app.create_named::<BalloonHint>(Some(f.id()), "BalloonHint1");
    app[bh].set_title("Required");
    app[bh].set_description("Enter a name");
    app.with_taken_as::<BalloonHint, _>(bh, |app, b| b.show_hint(app, e.id()));
    let w = app[bh].window().unwrap();
    let r = app.control(w).unwrap().ctl().bounds();
    // Under the edit (screen 120,130 .. 240,154), the stem under its middle.
    assert_eq!(r.top, 154);
    let win = ccl::notifier::window_of(&app, w).unwrap();
    let Some(Stem::Top(x)) = win.content().stem else {
        panic!("{:?}", win.content().stem)
    };
    assert_eq!(r.left + x, 180);
    // Near the bottom of the screen it goes above.
    place(&mut app, e, "", Some(Rect::bounds(20, 600, 120, 24)));
    app.with_taken_as::<BalloonHint, _>(bh, |app, b| b.show_hint(app, e.id()));
    let w2 = app[bh].window().unwrap();
    assert!(
        !app.control(w).is_some_and(|c| c.ctl().visible()),
        "the old balloon closed"
    );
    let r2 = app.control(w2).unwrap().ctl().bounds();
    assert_eq!(r2.bottom, 700);
    assert!(matches!(
        ccl::notifier::window_of(&app, w2).unwrap().content().stem,
        Some(Stem::Bottom(_))
    ));
    // A click closes it.
    app.click_at(w2, Point::new(30, 20));
    assert!(!app[bh].showing());
}

#[cfg(feature = "notifications")]
#[test]
fn popup_notifier_shows_from_visible_and_hides_on_its_close_box() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_named::<PopupNotifier>(Some(f.id()), "PopupNotifier1");
    app[p].set_title("Hello");
    app[p].set_text("World");
    app[p].set_visible(true);
    app.idle();
    let w = app[p].window().expect("shown at idle");
    let closed = Rc::new(Cell::new(false));
    let c = closed.clone();
    app[p].on_close.set(move |_, _, _| c.set(true));
    let cw = app.control(w).unwrap().ctl().width();
    app.click_at(w, Point::new(cw - 12, 12));
    assert!(closed.get() && !app[p].visible());
    app.with_taken_as::<PopupNotifier, _>(p, |app, x| x.show_at_pos(app, 10, 20));
    let w = app[p].window().unwrap();
    assert_eq!(
        app.control(w).unwrap().ctl().bounds().top_left(),
        Point::new(10, 20)
    );
}

/// CTRLS-26: a spinner on a form that is not showing stands still.
// Ticket CTRLS-26.
#[test]
fn activity_indicator_on_a_hidden_form_does_not_animate() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create_control::<ActivityIndicator>(Some(f.id()), f.id());
    app[a].set_frame_delay(1);
    app[a].set_animate(true);
    for _ in 0..4 {
        app.idle();
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(app[a].frame(), 0);
}
