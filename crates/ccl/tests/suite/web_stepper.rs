//! `Stepper` (feature `stepper`): steps and their states, layout and hit
//! testing, clicks and keys, the wizard it follows, accessibility and
//! streaming.  `stepper_render` (ignored) draws it at 192 DPI.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::prelude::*;
use ccl::stepper::{StepClick, StepState, StepStatus, Stepper, StepperOrientation};
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn stepper(app: &mut App, f: ComponentId, steps: &[&str]) -> Handle<Stepper> {
    let s = app.create_control::<Stepper>(Some(f), f);
    app[s].ctl_mut().set_bounds(10, 10, 400, 64);
    app[s].ctl_mut().set_name("Stepper1");
    for (i, c) in steps.iter().enumerate() {
        app[s].add_step(*c, if i == 0 { "Sign in" } else { "" });
    }
    s
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(500, 300);
    f
}

#[test]
fn stepper_states_follow_the_current_step() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(
        &mut app,
        f.id(),
        &["Account", "Details", "Payment", "Confirm"],
    );
    app[s].set_current_step(2);
    let st: Vec<StepStatus> = (0..4).map(|i| app[s].status(i)).collect();
    assert_eq!(
        st,
        [
            StepStatus::Done,
            StepStatus::Done,
            StepStatus::Current,
            StepStatus::Upcoming
        ]
    );
    app[s].steps_mut().get_mut(1).unwrap().state = StepState::Error;
    app[s].steps_mut().get_mut(3).unwrap().state = StepState::Disabled;
    assert_eq!(app[s].status(1), StepStatus::Error);
    assert_eq!(app[s].status(3), StepStatus::Disabled);
    // A step set done after the current one shows done.
    app[s].steps_mut().get_mut(3).unwrap().state = StepState::Done;
    assert_eq!(app[s].status(3), StepStatus::Done);
}

#[test]
fn stepper_lays_out_rows_and_columns() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(&mut app, f.id(), &["A", "B", "C"]);
    let r = app[s].step_rects(16);
    assert_eq!(r.len(), 3);
    assert!(r[0].circle.right < r[1].circle.left && r[1].circle.right < r[2].circle.left);
    assert_eq!(r[0].circle.top, r[2].circle.top);
    assert!(
        r[0].caption.top > r[0].circle.bottom,
        "captions under the circles"
    );
    assert_eq!(r[2].cell.right, 400, "the steps share the width");
    app[s].set_orientation(StepperOrientation::Vertical);
    app[s].ctl_mut().set_bounds(10, 10, 200, 180);
    let r = app[s].step_rects(16);
    assert!(r[0].circle.bottom < r[1].circle.top && r[0].circle.left == r[1].circle.left);
    assert!(
        r[0].caption.left > r[0].circle.right,
        "captions beside the circles"
    );
    // Hit testing: a point in the second row is the second step.
    let p = Point::new(r[1].cell.left + 5, r[1].cell.top + 5);
    assert_eq!(app[s].step_at(&app, p), Some(1));
}

#[test]
fn stepper_clicks_go_back_but_not_ahead() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(&mut app, f.id(), &["A", "B", "C", "D"]);
    app[s].set_current_step(2);
    app.show_form(f.id());
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[s]
        .on_step_click
        .set(move |_, _, a| l.borrow_mut().push(format!("click {}", a.index)));
    let l = log.clone();
    app[s].on_change.set(move |_, sender, _| {
        l.borrow_mut().push(format!(
            "change {:?}",
            sender.get_prop("CurrentStep").unwrap()
        ))
    });
    let r = app[s].step_rects(app.metrics().text_height(&Font::default()));
    let at = |i: usize| Point::new(10 + r[i].circle.left + 5, 10 + r[i].circle.top + 5);
    // Ahead: not with scDone.
    app.click_at(f.id(), at(3));
    assert_eq!(app[s].current_step(), 2);
    assert!(log.borrow().is_empty());
    // Back: yes.
    app.click_at(f.id(), at(0));
    assert_eq!(app[s].current_step(), 0);
    assert_eq!(*log.borrow(), ["click 0", "change Int(0)"]);
    // OnStepClick may refuse.
    app[s].set_clickable(StepClick::Any);
    app[s].on_step_click.set(|_, _, a| a.allow = a.index != 3);
    app.click_at(f.id(), at(3));
    assert_eq!(app[s].current_step(), 0);
    app.click_at(f.id(), at(2));
    assert_eq!(app[s].current_step(), 2);
    app[s].set_clickable(StepClick::None);
    assert!(!app[s].is_clickable(0));
}

#[test]
fn stepper_keys_move_the_focus_and_choose() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(&mut app, f.id(), &["A", "B", "C", "D"]);
    app[s].set_current_step(3);
    app.show_form(f.id());
    app.set_focus(s.id());
    assert_eq!(app[s].focused_step(), 3);
    app.key_down(VirtualKey::LEFT, ShiftState::empty());
    app.key_down(VirtualKey::LEFT, ShiftState::empty());
    assert_eq!(app[s].focused_step(), 1);
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(app[s].current_step(), 1);
    app.key_down(VirtualKey::HOME, ShiftState::empty());
    assert_eq!(app[s].focused_step(), 0);
    app.key_down(VirtualKey::END, ShiftState::empty());
    assert_eq!(app[s].focused_step(), 3);
    // Vertical: Up and Down.
    app[s].set_orientation(StepperOrientation::Vertical);
    app.key_down(VirtualKey::UP, ShiftState::empty());
    assert_eq!(app[s].focused_step(), 2);
    app.key_down(VirtualKey::SPACE, ShiftState::empty());
    assert_eq!(
        app[s].current_step(),
        1,
        "step 2 is ahead of the current one: not clickable"
    );
}

#[cfg(feature = "wizard")]
#[test]
fn stepper_follows_a_wizard() {
    use ccl::wizard::{Wizard, WizardPage};
    let mut app = pixel_app();
    let f = form(&mut app);
    let w = app.create_control::<Wizard>(Some(f.id()), f.id());
    let pages: Vec<ComponentId> = ["&Welcome", "Options", "Finish"]
        .iter()
        .map(|c| {
            let p = app.create_control::<WizardPage>(Some(f.id()), w.id());
            app[p].set_caption(*c);
            p.id()
        })
        .collect();
    let s = stepper(&mut app, f.id(), &[]);
    app[s].set_wizard(Some(w.id()));
    app.show_form(f.id());
    app.pump(1);
    assert_eq!(app[s].step_count(), 3);
    assert_eq!(app[s].views()[0].caption, "Welcome");
    assert_eq!(app[s].current_step(), 0);
    app.with_taken_as::<Wizard, _>(w.id(), |app, wz| wz.next(app));
    app.pump(1);
    assert_eq!(
        app[s].current_step(),
        1,
        "the active page is the current step"
    );
    assert_eq!(
        app.with_taken_as::<Stepper, _>(s.id(), |app, st| st.click_step(app, 0)),
        Some(true)
    );
    app.pump(1);
    assert_eq!(
        app.get::<Wizard>(w).unwrap().active_page(),
        Some(pages[0]),
        "a click on a step done moves the wizard back"
    );
    assert_eq!(app[s].current_step(), 0);
}

#[test]
fn stepper_tells_screen_readers_its_steps() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(&mut app, f.id(), &["Account", "Details", "Confirm"]);
    app[s].set_current_step(1);
    app.show_form(f.id());
    let tree = build_control_tree(&app, s.id()).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.role, R::List);
    let items = tree.children_of(tree.root);
    let got: Vec<(R, &str, bool, Option<&str>)> = items
        .iter()
        .map(|i| {
            (
                i.info.role,
                i.info.name.as_str(),
                i.info.states.selected,
                i.info.value.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (R::ListItem, "Step 1 of 3: Account", false, Some("done")),
            (R::ListItem, "Step 2 of 3: Details", true, Some("current")),
            (
                R::ListItem,
                "Step 3 of 3: Confirm",
                false,
                Some("not started")
            )
        ]
    );
    assert!(perform_action(
        &mut app,
        s.id(),
        items[0].item,
        &AccessAction::Click
    ));
    assert_eq!(app[s].current_step(), 0);
}

#[test]
fn stepper_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let s = stepper(&mut app, f.id(), &["Account", "Details"]);
    app[s].set_current_step(1);
    app[s].set_orientation(StepperOrientation::Vertical);
    app[s].set_clickable(StepClick::Any);
    app[s].steps_mut().get_mut(0).unwrap().state = StepState::Error;
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("CurrentStep = 1")
            && text.contains("Orientation = sorVertical")
            && text.contains("State = ssError")
            && text.contains("Description = 'Sign in'"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let s2 = app.find::<Stepper>(f2.id(), "Stepper1").unwrap();
    assert_eq!(app[s2].steps().len(), 2);
    assert_eq!(
        (
            app[s2].current_step(),
            app[s2].orientation(),
            app[s2].clickable()
        ),
        (1, StepperOrientation::Vertical, StepClick::Any)
    );
    assert_eq!(app[s2].steps().get(0).unwrap().state, StepState::Error);
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn stepper_render() {
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        render::theme(&mut app, theme);
        let f = form(&mut app);
        let a = stepper(
            &mut app,
            f.id(),
            &["Account", "Details", "Payment", "Confirm"],
        );
        app[a].set_current_step(2);
        app[a].ctl_mut().set_bounds(0, 0, 460, 74);
        let b = stepper(
            &mut app,
            f.id(),
            &["Account", "Details", "Payment", "Confirm"],
        );
        app[b].set_current_step(1);
        app[b].steps_mut().get_mut(2).unwrap().state = StepState::Error;
        app[b].steps_mut().get_mut(2).unwrap().description = "Card declined".into();
        app[b].steps_mut().get_mut(1).unwrap().description = "Your address".into();
        app[b].ctl_mut().set_bounds(0, 0, 460, 74);
        let c = stepper(
            &mut app,
            f.id(),
            &["Choose a plan", "Create an account", "Pay", "Done"],
        );
        app[c].set_orientation(StepperOrientation::Vertical);
        app[c].steps_mut().get_mut(1).unwrap().description = "Name, email and password".into();
        app[c].set_current_step(1);
        app[c].ctl_mut().set_bounds(0, 0, 300, 200);
        let d = stepper(&mut app, f.id(), &["One", "Two", "Three"]);
        app[d].set_current_step(1);
        app[d].ctl_mut().set_bounds(0, 0, 360, 74);
        app[d].ctl_mut().set_enabled(false);
        render::sheet(
            &app,
            "stepper",
            theme,
            &[
                ("current 3", a.id(), false),
                ("error, focus", b.id(), true),
                ("vertical", c.id(), false),
                ("disabled", d.id(), false),
            ],
        );
        render::reset();
    }
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI), for looking at
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[allow(dead_code)]
mod render {
    use ccl::graphics::{Canvas, Image};
    use ccl::prelude::*;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    /// Where the pictures go: `CCL_SHOTS`, else a folder in the temp directory.
    pub fn dir() -> std::path::PathBuf {
        let d = std::env::var_os("CCL_SHOTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("ccl-shots"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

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

    /// The high contrast black colors (Windows' "High Contrast Black").
    pub fn hc_black_style() -> ccl::styles::Style {
        use ccl::types::SystemColor as S;
        let mut st = ccl::styles::Style::new("HC Test Black", true);
        for s in S::ALL {
            let v: u32 = match s {
                S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
                S::HighlightText => 0x000000,
                S::GrayText => 0x3FF23F,
                S::HotLight => 0xFFFF00,
                S::BtnText
                | S::WindowText
                | S::MenuText
                | S::InfoText
                | S::CaptionText
                | S::InactiveCaptionText => 0xFFFFFF,
                S::BtnShadow
                | S::BtnHighlight
                | S::WindowFrame
                | S::ActiveBorder
                | S::InactiveBorder
                | S::DkShadow3D
                | S::Light3D => 0xFFFFFF,
                _ => 0x000000,
            };
            st.set_color(
                *s,
                Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            );
        }
        st
    }

    /// Sets theme `theme` ("light", "dark", "hc") on `app`.
    pub fn theme(app: &mut App, theme: &str) {
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                ccl::visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(hc_black_style());
                assert!(app.set_style("HC Test Black"));
                ccl::visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                ccl::visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
    }

    /// A contact sheet: `cells` (label, control, focused) in a column on
    /// the form color, written as `name-theme.png`.
    pub fn sheet(app: &App, name: &str, theme: &str, cells: &[(&str, ComponentId, bool)]) {
        let label_w = 120;
        let lw = label_w
            + cells
                .iter()
                .map(|c| app.control(c.1).unwrap().ctl().width())
                .max()
                .unwrap_or(0)
            + 24;
        let heights: Vec<i32> = cells
            .iter()
            .map(|c| app.control(c.1).unwrap().ctl().height() + 16)
            .collect();
        let lh = heights.iter().sum::<i32>() + 8;
        ccl::visuals::set_motion_override(Some(false));
        let img = render(lw, lh, 192, |c| {
            c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
            let font = Font::default();
            let mut y = 8;
            for ((label, id, focused), h) in cells.iter().zip(&heights) {
                c.text_out(Point::new(6, y + 4), label, &font, Color::WINDOW_TEXT);
                ccl::visuals::set_focus_cues_for_paint(true);
                paint_control(app, *id, c, Point::new(label_w, y), *focused);
                y += h;
            }
        });
        std::fs::write(dir().join(format!("{name}-{theme}.png")), img.save_png()).unwrap();
    }

    /// Back to the defaults after a sheet.
    pub fn reset() {
        ccl::visuals::set_high_contrast_override(None);
        ccl::visuals::set_motion_override(None);
    }
}
