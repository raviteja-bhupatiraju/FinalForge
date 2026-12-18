//! Per-monitor DPI (`ccl::dpi`): a form designed at 96 PPI scaled to 144
//! (bounds, border spacing, constraints, anchors, fonts, image lists), a
//! simulated monitor DPI change, `.rfm` `PixelsPerInch`, and on Windows the
//! `WM_DPICHANGED` / `WM_GETDPISCALEDSIZE` handlers of a real window.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::dpi::{self, DpiChangedArgs};
use ccl::graphics::{ImageFilter, PenStyle, TextMetrics};
use ccl::prelude::*;
use ccl::widgetset::InputEvent;

fn bounds(app: &App, id: impl Into<ComponentId>) -> Rect {
    app.control(id.into()).unwrap().ctl().bounds()
}

#[test]
fn mul_div_and_font_height() {
    assert_eq!(dpi::mul_div(75, 144, 96), 113); // 112.5 rounds away from zero
    assert_eq!(dpi::mul_div(-75, 144, 96), -113);
    assert_eq!(dpi::mul_div(10, 96, 120), 8);
    assert_eq!(dpi::mul_div(5, 1, 0), 5);
    // A negative divisor rounds away from zero too (as Windows' MulDiv).
    assert_eq!(dpi::mul_div(3, 1, -2), -2);
    assert_eq!(dpi::mul_div(-3, 1, -2), 2);
    assert_eq!(dpi::mul_div(-3, 1, 2), -2);
    // A font's size is in points: its pixel height follows the DPI.
    assert_eq!(dpi::font_height(9, 96), -12);
    assert_eq!(dpi::font_height(9, 144), -18);
    assert_eq!(dpi::font_height(0, 144), -18, "0: the default 9 points");
    assert_eq!(dpi::font_height(12, 120), -20);
}

#[test]
fn change_scale_96_to_144_scales_the_design() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(50, 60, 300, 200);
    let ok = app.create_control::<Button>(Some(f.id()), f.id());
    let edit = app.create_control::<Edit>(Some(f.id()), f.id());
    let panel = app.create_control::<Panel>(Some(f.id()), f.id());
    {
        let c = app.control_mut(ok).unwrap().ctl_mut();
        c.set_bounds(215, 165, 75, 25);
        c.set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
    {
        let c = app.control_mut(edit).unwrap().ctl_mut();
        c.set_bounds(10, 10, 280, 23);
        c.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        c.set_constraints(SizeConstraints {
            min_width: 100,
            min_height: 0,
            max_width: 0,
            max_height: 40,
        });
        c.font.size = 10;
    }
    {
        let c = app.control_mut(panel).unwrap().ctl_mut();
        c.set_bounds(10, 40, 100, 100);
        c.set_border_spacing(BorderSpacing {
            left: 2,
            top: 4,
            right: 0,
            bottom: 0,
            around: 6,
        });
    }
    app.sync();
    assert_eq!(bounds(&app, ok), Rect::bounds(215, 165, 75, 25));

    app.change_scale(f, 144, 96);
    app.sync();
    // A top-level form keeps its position; its client size scales.
    assert_eq!(bounds(&app, f), Rect::bounds(50, 60, 450, 300));
    // Edges scale one by one: 215..290 -> 323..435, 165..190 -> 248..285.
    assert_eq!(bounds(&app, ok), Rect::new(323, 248, 435, 285));
    assert_eq!(bounds(&app, edit), Rect::new(15, 15, 435, 50));
    let e = app.control(edit).unwrap().ctl();
    assert_eq!(
        e.constraints(),
        SizeConstraints {
            min_width: 150,
            min_height: 0,
            max_width: 0,
            max_height: 60
        }
    );
    assert_eq!(e.font.size, 10, "points do not change");
    assert_eq!(
        app.control(panel).unwrap().ctl().border_spacing(),
        BorderSpacing {
            left: 3,
            top: 6,
            right: 0,
            bottom: 0,
            around: 9
        }
    );

    // The anchors keep the scaled distances: OK stays 15 px from the right
    // and bottom edges, the edit 15 px from the right one.
    app.control_mut(f).unwrap().ctl_mut().set_size(600, 400);
    app.sync();
    assert_eq!(bounds(&app, ok), Rect::new(473, 348, 585, 385));
    assert_eq!(bounds(&app, edit), Rect::new(15, 15, 585, 50));

    // ScaleForPPI from 96 and back.
    app.scale_for_ppi(f, 48);
    app.sync();
    assert_eq!(bounds(&app, f).size(), Size::new(300, 200));
}

/// A 480 x 360 form scaled to 125, 150, 175 and 200 %: edges scale one by
/// one (touching controls still touch, nothing drifts apart or overlaps),
/// the form keeps its proportions to a pixel, and a font's pixel height is
/// the points at that DPI.
#[test]
fn design_scales_consistently_at_125_150_175_and_200_percent() {
    for ppi in [96, 120, 144, 168, 192] {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(10, 10, 480, 360);
        let a = app.create_control::<Panel>(Some(f.id()), f.id());
        let b = app.create_control::<Panel>(Some(f.id()), f.id());
        app.control_mut(a)
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 161, 99);
        app.control_mut(b)
            .unwrap()
            .ctl_mut()
            .set_bounds(161, 99, 319, 261);
        app.sync();
        app.scale_for_ppi(f, ppi);
        app.sync();
        let (ra, rb) = (bounds(&app, a), bounds(&app, b));
        assert_eq!(
            (ra.right, ra.bottom),
            (rb.left, rb.top),
            "touching controls still touch at {ppi}"
        );
        assert_eq!(
            (rb.right, rb.bottom),
            (dpi::mul_div(480, ppi, 96), dpi::mul_div(360, ppi, 96)),
            "the far edge is the scaled client edge at {ppi}"
        );
        assert_eq!(
            bounds(&app, f).size(),
            Size::new(dpi::mul_div(480, ppi, 96), dpi::mul_div(360, ppi, 96))
        );
        assert_eq!(dpi::font_height(9, ppi), -dpi::mul_div(9, ppi, 72));
    }
}

#[test]
fn monitor_dpi_change_fires_before_and_after_and_keeps_logical_bounds() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 320, 240);
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(8, 8, 75, 25);
    app.sync();
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let l = log.clone();
    app.on_before_monitor_dpi_changed(f, move |app, form, a: DpiChangedArgs| {
        l.borrow_mut().push(format!(
            "before {} {} ppi={}",
            a.old_ppi,
            a.new_ppi,
            app.form_ppi(form)
        ));
    });
    let l = log.clone();
    app.on_after_monitor_dpi_changed(f, move |app, form, a: DpiChangedArgs| {
        l.borrow_mut().push(format!(
            "after {} {} ppi={}",
            a.old_ppi,
            a.new_ppi,
            app.form_ppi(form)
        ));
    });
    assert_eq!(app.form_ppi(f), 96);

    // The widgetset's first report (the window was made at 96): quiet.
    app.handle_input(InputEvent::DpiChanged {
        form: f.id(),
        ppi: 96,
    });
    assert!(log.borrow().is_empty());

    // Moved to a 150 % monitor (WM_DPICHANGED).
    app.handle_input(InputEvent::DpiChanged {
        form: f.id(),
        ppi: 144,
    });
    assert_eq!(
        *log.borrow(),
        vec![
            "before 96 144 ppi=96".to_string(),
            "after 96 144 ppi=144".to_string()
        ]
    );
    assert_eq!(app.form_ppi(f), 144);
    // CCL coordinates are logical: the widgetset maps them at 144.
    assert_eq!(bounds(&app, f), Rect::bounds(0, 0, 320, 240));
    assert_eq!(bounds(&app, b), Rect::bounds(8, 8, 75, 25));

    // The same DPI again: nothing happens.
    app.monitor_dpi_changed(f, 144);
    assert_eq!(log.borrow().len(), 2);
    // And back.
    app.monitor_dpi_changed(f, 96);
    assert_eq!(log.borrow()[3], "after 144 96 ppi=96");
}

/// Records what is drawn and reports a DPI.
struct Recorder {
    ppi: i32,
    drawn: Vec<(Rect, i32)>,
}
impl TextMetrics for Recorder {
    fn text_extent(&self, _text: &str, _font: &Font) -> Size {
        Size::default()
    }
}
impl Canvas for Recorder {
    fn pixels_per_inch(&self) -> i32 {
        self.ppi
    }
    fn fill_rect(&mut self, _r: Rect, _color: Color) {}
    fn frame_rect(&mut self, _r: Rect, _color: Color) {}
    fn line(&mut self, _from: Point, _to: Point, _color: Color, _style: PenStyle) {}
    fn text_out(&mut self, _pos: Point, _text: &str, _font: &Font, _color: Color) {}
    fn set_clip(&mut self, _r: Option<Rect>) -> Option<Rect> {
        None
    }
    fn set_origin(&mut self, _origin: Point) -> Point {
        Point::default()
    }
    fn origin(&self) -> Point {
        Point::default()
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        self.drawn
            .push((Rect::bounds(pos.x, pos.y, img.width, img.height), img.width));
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        _src: Rect,
        _opacity: u8,
        _filter: ImageFilter,
    ) {
        self.drawn.push((dest, img.width));
    }
}

#[test]
fn image_list_picks_the_best_size_for_the_dpi() {
    let mut il = ccl::imglist::ImageList::default();
    let i = il.add(Image::new(16, 16));
    let plain = il.add(Image::new(16, 16));
    il.add_variant(i, Image::new(32, 32));
    il.add_variant(i, Image::new(24, 24));
    let w = |il: &ccl::imglist::ImageList, idx, ppi| il.image_for_ppi(idx, ppi).unwrap().width;
    assert_eq!(w(&il, i, 96), 16);
    assert_eq!(
        w(&il, i, 120),
        24,
        "20 px wanted: the smallest that is big enough"
    );
    assert_eq!(w(&il, i, 144), 24);
    assert_eq!(w(&il, i, 168), 32);
    assert_eq!(w(&il, i, 192), 32);
    assert_eq!(w(&il, i, 288), 32, "none big enough: the largest");
    assert_eq!(
        w(&il, plain, 144),
        16,
        "no variants: the image (the canvas scales it)"
    );

    // Drawing at 144: the 24 px image into the 16x16 logical cell.
    let mut c = Recorder {
        ppi: 144,
        drawn: Vec::new(),
    };
    il.draw(&mut c, Point::new(4, 5), i, true);
    il.draw(&mut c, Point::new(30, 5), plain, false);
    assert_eq!(
        c.drawn,
        vec![
            (Rect::bounds(4, 5, 16, 16), 24),
            (Rect::bounds(30, 5, 16, 16), 16)
        ]
    );
    let mut c = Recorder {
        ppi: 96,
        drawn: Vec::new(),
    };
    il.draw(&mut c, Point::new(0, 0), i, true);
    assert_eq!(c.drawn, vec![(Rect::bounds(0, 0, 16, 16), 16)]);

    // Variants follow their image.
    il.delete(0);
    assert_eq!(w(&il, 0, 144), 16);
}

const FORM_AT_120: &str = "object Form1: Form
  Left = 10
  Top = 20
  Width = 600
  Height = 480
  PixelsPerInch = 120
  object Button1: Button
    Left = 40
    Top = 80
    Width = 100
    Height = 30
  end
end
";

#[test]
fn rfm_pixels_per_inch_scales_to_96_on_load() {
    let mut app = App::headless();
    let report = ccl::rfm::load(&mut app, FORM_AT_120).unwrap();
    let f = report.root.unwrap();
    assert_eq!(bounds(&app, f), Rect::bounds(10, 20, 480, 384));
    let b = app.find_component(f, "Button1").unwrap();
    assert_eq!(bounds(&app, b), Rect::bounds(32, 64, 80, 24));
    // Saved at CCL's 96: no PixelsPerInch any more.
    let text = ccl::rfm::write(&app, f);
    assert!(!text.contains("PixelsPerInch"), "{text}");

    // `Scaled = False`: as designed, and the PPI is kept.
    let mut app = App::headless();
    let unscaled = FORM_AT_120.replace(
        "  PixelsPerInch = 120\n",
        "  PixelsPerInch = 120\n  Scaled = False\n",
    );
    let f = ccl::rfm::load(&mut app, &unscaled).unwrap().root.unwrap();
    assert_eq!(bounds(&app, f), Rect::bounds(10, 20, 600, 480));
    assert!(ccl::rfm::write(&app, f).contains("PixelsPerInch = 120"));
}

/// The Win32 handlers on a real window: `WM_GETDPISCALEDSIZE` answers the
/// size that keeps the client area's logical size, `WM_DPICHANGED` takes
/// the suggested rectangle and reaches the form's handlers.  (The window's
/// real DPI stays the monitor's; only the messages are simulated.)
#[cfg(windows)]
#[test]
fn win32_dpi_messages_reach_the_form() {
    use ccl::widgetsets::win32::ffi::*;
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let f = app.create_form::<Form>();
    // Far off the screen: a test does not flash a window at the user.
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 300, 200);
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(8, 8, 75, 25);
    app.show_form(f);
    app.process_messages();
    let hwnd = app.native_window(f.id()).unwrap() as HWND;
    let base = unsafe { GetDpiForWindow(hwnd) } as i32;
    assert_eq!(app.form_ppi(f), base, "the window reported its DPI");
    let new = base * 3 / 2;
    let log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::default();
    let l = log.clone();
    app.on_after_monitor_dpi_changed(f, move |_, _, a| {
        l.borrow_mut().push((a.old_ppi, a.new_ppi))
    });

    unsafe {
        let mut cr = RECT::default();
        GetClientRect(hwnd, &mut cr);
        let mut size = SIZE::default();
        assert_eq!(
            SendMessageW(
                hwnd,
                WM_GETDPISCALEDSIZE,
                new as WPARAM,
                &mut size as *mut SIZE as LPARAM
            ),
            1
        );
        let mut want = RECT {
            left: 0,
            top: 0,
            right: dpi::mul_div(cr.right, new, base),
            bottom: dpi::mul_div(cr.bottom, new, base),
        };
        AdjustWindowRectExForDpi(
            &mut want,
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            0,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            new as u32,
        );
        assert_eq!(
            (size.cx, size.cy),
            (want.right - want.left, want.bottom - want.top)
        );

        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        let suggested = RECT {
            left: wr.left + 10,
            top: wr.top + 10,
            right: wr.left + 10 + size.cx,
            bottom: wr.top + 10 + size.cy,
        };
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            (new as usize) | ((new as usize) << 16),
            &suggested as *const RECT as LPARAM,
        );
        let mut now = RECT::default();
        GetWindowRect(hwnd, &mut now);
        assert_eq!(
            (now.left, now.top, now.right, now.bottom),
            (
                suggested.left,
                suggested.top,
                suggested.right,
                suggested.bottom
            )
        );
    }
    app.process_messages();
    assert_eq!(*log.borrow(), vec![(base, new)]);
    assert_eq!(app.form_ppi(f), new);
    app.close_form(f);
    app.process_messages();
}
