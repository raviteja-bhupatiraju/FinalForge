//! Page and pane transitions (`Transition`, `TransitionDuration`): the
//! properties stream and show in the inspector, `ttNone` and reduced
//! motion never start one, the headless widgetset logs what it is asked,
//! and on Win32 a real (off-screen) page control animates in an overlay
//! window that goes away when it is done.

#![cfg(all(
    feature = "animation",
    feature = "ext-containers",
    feature = "notifications"
))]

use std::sync::Mutex;

use ccl::cardpanel::{Card, CardPanel};
use ccl::categorypanel::CategoryPanel;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::forms::Form;
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::splitview::SplitView;
use ccl::transition::{DEFAULT_TRANSITION_MS, Transition};
use ccl::utils::set_reduced_motion;
use ccl::widgetset::NoGui;

/// Reduced motion is process-wide: the tests that depend on it take turns.
static MOTION: Mutex<()> = Mutex::new(());

fn motion(reduced: bool) -> std::sync::MutexGuard<'static, ()> {
    let g = MOTION.lock().unwrap_or_else(|e| e.into_inner());
    set_reduced_motion(Some(reduced));
    g
}

const FORM: &str = "object Form1: Form
  Left = 0
  Top = 0
  Width = 400
  Height = 300
  object PageControl1: PageControl
    Width = 200
    Height = 150
    Transition = ttSlideLeft
    TransitionDuration = 350
    object TabSheet1: TabSheet
      Caption = 'One'
    end
    object TabSheet2: TabSheet
      Caption = 'Two'
    end
  end
  object CardPanel1: CardPanel
    Transition = ttFade
    TransitionDuration = 120
  end
  object Notebook1: Notebook
    Transition = ttSlideUp
  end
  object PageList1: PageList
    Transition = ttSlideDown
    TransitionDuration = 90
  end
  object NavigationPane1: NavigationPane
    Transition = ttZoom
  end
  object SplitView1: SplitView
    Transition = ttSlideRight
    TransitionDuration = 250
  end
  object CategoryPanel1: CategoryPanel
    Transition = ttFade
    TransitionDuration = 0
  end
  object DesktopAlert1: DesktopAlert
    Transition = ttFade
    TransitionDuration = 300
  end
  object PopupNotifier1: PopupNotifier
    Transition = ttSlideUp
  end
end
";

const EXPECTED: &[(&str, &str, i64)] = &[
    ("PageControl1", "ttSlideLeft", 350),
    ("CardPanel1", "ttFade", 120),
    ("Notebook1", "ttSlideUp", DEFAULT_TRANSITION_MS as i64),
    ("PageList1", "ttSlideDown", 90),
    ("NavigationPane1", "ttZoom", DEFAULT_TRANSITION_MS as i64),
    ("SplitView1", "ttSlideRight", 250),
    ("CategoryPanel1", "ttFade", 0),
    ("DesktopAlert1", "ttFade", 300),
    ("PopupNotifier1", "ttSlideUp", DEFAULT_TRANSITION_MS as i64),
];

fn check_props(app: &App, root: ComponentId) {
    for (name, kind, ms) in EXPECTED {
        let id = app
            .find_component(root, name)
            .unwrap_or_else(|| panic!("{name} loaded"));
        let c = app.get_dyn(id).unwrap();
        assert_eq!(
            c.get_prop("Transition"),
            Some(Value::Ident(kind.to_string())),
            "{name}.Transition"
        );
        assert_eq!(
            c.get_prop("TransitionDuration"),
            Some(Value::Int(*ms)),
            "{name}.TransitionDuration"
        );
    }
}

#[test]
fn transitions_stream_round_trip() {
    let mut app = App::headless();
    let report = ccl::rfm::load(&mut app, FORM).expect("loads");
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let root = report.root.unwrap();
    check_props(&app, root);
    let text = ccl::rfm::write(&app, root);
    assert!(
        text.contains("Transition = ttSlideLeft") && text.contains("TransitionDuration = 350"),
        "{text}"
    );
    // `TransitionDuration = 0` differs from the default (200) and stays.
    assert!(text.contains("TransitionDuration = 0"), "{text}");
    let mut app2 = App::headless();
    let root2 = ccl::rfm::load(&mut app2, &text)
        .expect("loads again")
        .root
        .unwrap();
    check_props(&app2, root2);
    assert_eq!(ccl::rfm::write(&app2, root2), text, "the same text again");
}

#[test]
fn transitions_default_to_none_and_are_not_written() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p = app.get::<PageControl>(pc).unwrap();
    assert_eq!(
        (p.transition(), p.transition_duration()),
        (Transition::None, DEFAULT_TRANSITION_MS)
    );
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        !text.contains("Transition"),
        "defaults are not streamed: {text}"
    );
}

#[test]
fn transitions_offer_their_values_to_the_inspector() {
    let all = [
        "ttNone",
        "ttFade",
        "ttSlideLeft",
        "ttSlideRight",
        "ttSlideUp",
        "ttSlideDown",
        "ttZoom",
    ];
    let mut app = App::headless();
    let root = ccl::rfm::load(&mut app, FORM).unwrap().root.unwrap();
    for (name, _, _) in EXPECTED {
        let id = app.find_component(root, name).unwrap();
        let c = app.get_dyn(id).unwrap();
        assert_eq!(
            c.enum_values("Transition").as_deref(),
            Some(&all[..]),
            "{name}: the inspector's list"
        );
        let props = c.prop_list();
        let t = props
            .iter()
            .find(|p| p.name == "Transition")
            .unwrap_or_else(|| panic!("{name} publishes Transition"));
        assert_eq!(t.kind, ccl::reflect::PropKind::Ident);
        assert!(
            props
                .iter()
                .any(|p| p.name == "TransitionDuration" && p.kind == ccl::reflect::PropKind::Int)
        );
    }
    // Set from the inspector (by name).
    let pc = app.find_component(root, "PageControl1").unwrap();
    app.get_dyn_mut(pc)
        .unwrap()
        .set_prop("Transition", Value::Ident("ttZoom".into()))
        .unwrap();
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().transition(),
        Transition::Zoom
    );
    assert!(
        app.get_dyn_mut(pc)
            .unwrap()
            .set_prop("Transition", Value::Ident("ttBogus".into()))
            .is_err()
    );
}

/// A headless form with a page control of two pages, shown.
fn page_form(app: &mut App, kind: Transition) -> (ComponentId, ComponentId, [ComponentId; 2]) {
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let a = app.create_control::<TabSheet>(Some(f.id()), pc.id()).id();
    let b = app.create_control::<TabSheet>(Some(f.id()), pc.id()).id();
    app.get_mut::<PageControl>(pc).unwrap().set_transition(kind);
    app.show_form(f);
    app.pump(2);
    (f.id(), pc.id(), [a, b])
}

fn nogui_log(app: &mut App) -> Vec<String> {
    app.widgetset_as::<NoGui>()
        .unwrap()
        .take_log()
        .into_iter()
        .filter(|l| l.starts_with("transition"))
        .collect()
}

#[test]
fn transitions_tt_none_switch_does_nothing() {
    let _g = motion(false);
    let mut app = App::headless();
    let (_, pc, [a, b]) = page_form(&mut app, Transition::None);
    nogui_log(&mut app);
    app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(b))));
    app.pump(1);
    assert!(
        nogui_log(&mut app).is_empty(),
        "ttNone asks the widgetset for nothing"
    );
    assert!(!app.transition_active(pc));
    assert!(
        app.control(b).unwrap().ctl().visible() && !app.control(a).unwrap().ctl().visible(),
        "switched at once"
    );
}

#[test]
fn transitions_headless_switch_at_once_and_log() {
    let _g = motion(false);
    let mut app = App::headless();
    let (_, pc, [a, b]) = page_form(&mut app, Transition::Fade);
    nogui_log(&mut app);
    app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(b))));
    let log = nogui_log(&mut app);
    assert_eq!(
        log,
        vec![format!(
            "transition {pc:?} ttFade 200ms {} -> {}",
            app.debug_name(a),
            app.debug_name(b)
        )]
    );
    // Headless: nothing animates, the new page shows at once.
    assert!(!app.transition_active(pc));
    assert!(app.control(b).unwrap().ctl().visible() && !app.control(a).unwrap().ctl().visible());
    // Selecting the page shown asks for nothing.
    app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(b))));
    assert!(nogui_log(&mut app).is_empty());
}

#[test]
fn transitions_reduced_motion_starts_none() {
    let _g = motion(true);
    let mut app = App::headless();
    let (_, pc, [_, b]) = page_form(&mut app, Transition::SlideLeft);
    nogui_log(&mut app);
    app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(b))));
    assert!(
        nogui_log(&mut app).is_empty(),
        "reduced motion: no transition at all"
    );
    assert!(app.control(b).unwrap().ctl().visible());
    set_reduced_motion(None);
}

#[test]
fn transitions_of_decks_panes_and_panels() {
    let _g = motion(false);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cp = app.create_control::<CardPanel>(Some(f.id()), f.id());
    let cards: Vec<ComponentId> = (0..2)
        .map(|_| app.create_control::<Card>(Some(f.id()), cp.id()).id())
        .collect();
    app.get_mut::<CardPanel>(cp)
        .unwrap()
        .set_transition(Transition::SlideUp);
    app.get_mut::<CardPanel>(cp)
        .unwrap()
        .set_transition_duration(90);
    let sv = app.create_control::<SplitView>(Some(f.id()), f.id());
    app.get_mut::<SplitView>(sv)
        .unwrap()
        .set_transition(Transition::SlideRight);
    let cat = app.create_control::<CategoryPanel>(Some(f.id()), f.id());
    app.get_mut::<CategoryPanel>(cat)
        .unwrap()
        .set_transition(Transition::Fade);
    app.show_form(f);
    app.pump(2);
    nogui_log(&mut app);

    app.with_taken_as::<CardPanel, _>(cp, |app, c| assert!(c.next_card(app)));
    assert_eq!(
        nogui_log(&mut app),
        vec![format!(
            "transition {:?} ttSlideUp 90ms {} -> {}",
            cp.id(),
            app.debug_name(cards[0]),
            app.debug_name(cards[1])
        )]
    );
    // A page index set from code switches (and transitions) on the idle cycle.
    app.get_mut::<CardPanel>(cp).unwrap().set_active_index(0);
    app.pump(1);
    assert_eq!(nogui_log(&mut app).len(), 1);
    assert_eq!(
        app.get::<CardPanel>(cp).unwrap().active_card(),
        Some(cards[0])
    );

    // The split view's parent changes as a whole; the pane is closed at once
    // (no UseAnimation steps).
    app.with_taken_as::<SplitView, _>(sv, |app, s| assert!(s.close(app)));
    assert_eq!(
        nogui_log(&mut app),
        vec![format!("transition {:?} ttSlideRight 200ms - -> -", f.id())]
    );
    assert!(!app.get::<SplitView>(sv).unwrap().animating());
    assert_eq!(app.control(sv.id()).unwrap().ctl().width(), 0);

    app.with_taken_as::<CategoryPanel, _>(cat, |app, c| c.collapse(app));
    assert_eq!(
        nogui_log(&mut app),
        vec![format!("transition {:?} ttFade 200ms - -> -", f.id())]
    );
    assert!(app.get::<CategoryPanel>(cat).unwrap().collapsed());

    // While streaming or designing: never.
    let mut app = App::headless();
    ccl::rfm::load(&mut app, FORM).unwrap();
    app.pump(2);
    assert!(
        nogui_log(&mut app).is_empty(),
        "loading a form starts no transition"
    );
}

#[test]
fn transitions_of_desktop_alerts() {
    let _g = motion(false);
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let al = app.create::<ccl::notifier::DesktopAlert>(Some(f.id()));
    app.get_mut::<ccl::notifier::DesktopAlert>(al)
        .unwrap()
        .set_transition(Transition::Fade);
    app.get_mut::<ccl::notifier::DesktopAlert>(al)
        .unwrap()
        .set_header_text("Hello".to_string());
    nogui_log(&mut app);
    app.with_taken_as::<ccl::notifier::DesktopAlert, _>(al, |app, a| a.execute(app));
    let w = app
        .get::<ccl::notifier::DesktopAlert>(al)
        .unwrap()
        .window()
        .unwrap();
    assert_eq!(
        nogui_log(&mut app),
        vec![format!("transition {w:?} ttFade 200ms show")]
    );
    app.with_taken_as::<ccl::notifier::DesktopAlert, _>(al, |app, a| a.close(app));
    assert_eq!(
        nogui_log(&mut app),
        vec![format!("transition {w:?} ttFade 200ms hide")]
    );
    app.pump(2);
    assert!(!app.exists(w), "headless: closed at once");
}

#[test]
fn transitions_text_widgetset_records() {
    let _g = motion(false);
    let mut app = App::new(Box::new(
        ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let (_, pc, [_, b]) = page_form(&mut app, Transition::SlideDown);
    app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(b))));
    let ws = app
        .widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
        .unwrap();
    assert_eq!(ws.transitions, vec![format!("{pc:?} ttSlideDown 200ms")]);
    assert!(app.control(b).unwrap().ctl().visible());
}

// ---- Win32: the real overlay ---------------------------------------------

#[cfg(windows)]
mod win32 {
    use super::*;
    use ccl::extctrls::Panel;
    use ccl::graphics::Image;
    use ccl::widgetsets::win32::ffi::*;
    use ccl::widgetsets::win32::transition as wt;
    use std::time::{Duration, Instant};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowExW(parent: HWND, after: HWND, class: *const u16, title: *const u16) -> HWND;
    }

    fn find_overlay(parent: HWND) -> HWND {
        let class: Vec<u16> = "CCLTransition\0".encode_utf16().collect();
        unsafe {
            FindWindowExW(
                parent,
                std::ptr::null_mut(),
                class.as_ptr(),
                std::ptr::null(),
            )
        }
    }

    /// An off-screen Win32 form with a page control: page 1 has a red
    /// panel and a button, page 2 a blue panel.
    fn real_form(kind: Transition, ms: i32) -> (App, ComponentId, ComponentId, [ComponentId; 2]) {
        let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
        let f = app.create_form::<Form>();
        // Far off the screen: a test does not flash a window at the user.
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(-30000, -30000, 320, 240);
        let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
        app.control_mut(pc)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Client);
        let a = app.create_control::<TabSheet>(Some(f.id()), pc.id()).id();
        let b = app.create_control::<TabSheet>(Some(f.id()), pc.id()).id();
        for (page, color) in [(a, Color::Rgb(220, 40, 40)), (b, Color::Rgb(40, 60, 220))] {
            let p = app.create_control::<Panel>(Some(f.id()), page);
            let c = app.control_mut(p).unwrap().ctl_mut();
            c.set_bounds(10, 10, 120, 80);
            c.set_color(color);
        }
        let btn = app.create_control::<Button>(Some(f.id()), a);
        app.control_mut(btn)
            .unwrap()
            .ctl_mut()
            .set_bounds(150, 20, 80, 26);
        app.get_mut::<PageControl>(pc).unwrap().set_transition(kind);
        app.get_mut::<PageControl>(pc)
            .unwrap()
            .set_transition_duration(ms);
        app.show_form(f);
        app.pump(3);
        (app, f.id(), pc.id(), [a, b])
    }

    fn hwnd(app: &App, id: ComponentId) -> HWND {
        app.native_window(id).expect("has a window") as HWND
    }

    /// Pumps until `pc`'s transition ends (at most 3 s); how long it took.
    fn run_out(app: &mut App, pc: ComponentId) -> Duration {
        let t0 = Instant::now();
        while app.transition_active(pc) && t0.elapsed() < Duration::from_secs(3) {
            app.process_messages();
            std::thread::sleep(Duration::from_millis(4));
        }
        t0.elapsed()
    }

    fn select(app: &mut App, pc: ComponentId, page: ComponentId) {
        app.with_taken_as::<PageControl, _>(pc, |app, p| assert!(p.select_page(app, Some(page))));
    }

    fn red(p: u32) -> bool {
        let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
        r > 180 && g < 90 && b < 90
    }
    fn blue(p: u32) -> bool {
        let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
        b > 180 && r < 90 && g < 110
    }

    #[test]
    fn transitions_win32_fade_overlay_comes_and_goes() {
        let _g = motion(false);
        let (mut app, f, pc, [a, b]) = real_form(Transition::Fade, 150);
        let pch = hwnd(&app, pc);
        assert!(find_overlay(pch).is_null());
        select(&mut app, pc, b);
        // The overlay is up before the switch reaches the windows.
        let ov = find_overlay(pch);
        assert!(!ov.is_null(), "an overlay window in the page control");
        assert_eq!(wt::overlay_of(pc), Some(ov as usize));
        assert!(app.transition_active(pc));
        unsafe {
            assert_ne!(IsWindowVisible(ov), 0);
        }
        app.sync();
        // The new page is shown under the overlay; both pictures are taken.
        unsafe {
            assert_ne!(IsWindowVisible(hwnd(&app, b)), 0);
            assert_eq!(IsWindowVisible(hwnd(&app, a)), 0);
        }
        // Right over the page area.
        unsafe {
            let (mut o, mut p) = (RECT::default(), RECT::default());
            GetWindowRect(ov, &mut o);
            GetWindowRect(hwnd(&app, b), &mut p);
            assert_eq!(
                (o.left, o.top, o.right, o.bottom),
                (p.left, p.top, p.right, p.bottom),
                "the overlay covers the page"
            );
        }
        let start = wt::frame_at(pc, 0.0).expect("a frame");
        let end = wt::frame_at(pc, 1.0).expect("a frame");
        let mid = wt::frame_at(pc, 0.5).expect("a frame");
        // The panels sit at (10, 10) of the page (device pixels scale).
        let dpi = unsafe { GetDpiForWindow(pch) } as i32;
        let at = |img: &Image| img.pixel(30 * dpi / 96, 30 * dpi / 96);
        assert!(
            red(at(&start)),
            "the old page (red panel) at the start: {:08x}",
            at(&start)
        );
        assert!(
            blue(at(&end)),
            "the new page (blue panel) at the end: {:08x}",
            at(&end)
        );
        let m = at(&mid);
        assert!(
            !red(m) && !blue(m) && (m >> 16) & 255 > 60 && m & 255 > 60,
            "half way, a mix: {m:08x}"
        );
        // No black anywhere in the pictures (every window printed).
        for img in [&start, &end] {
            let black = img.pixels.iter().filter(|p| *p & 0xFF_FFFF == 0).count();
            assert!(
                black * 50 < img.pixels.len(),
                "{black} black pixels of {}",
                img.pixels.len()
            );
        }
        if let Ok(dir) = std::env::var("CCL_TRANSITION_PNG") {
            for (name, img) in [("start", &start), ("mid", &mid), ("end", &end)] {
                std::fs::write(
                    format!("{dir}/transition-win32-fade-{name}.png"),
                    img.save_png(),
                )
                .unwrap();
            }
        }
        let took = run_out(&mut app, pc);
        assert!(!app.transition_active(pc), "ended");
        assert!(
            took >= Duration::from_millis(100) && took < Duration::from_secs(2),
            "about its duration: {took:?}"
        );
        assert!(find_overlay(pch).is_null(), "the overlay is gone");
        assert!(wt::overlay_of(pc).is_none());
        unsafe {
            assert_ne!(IsWindowVisible(hwnd(&app, b)), 0, "the new page shows");
            assert_eq!(IsWindowVisible(hwnd(&app, a)), 0);
        }
        assert_eq!(app.get::<PageControl>(pc).unwrap().active_page(), Some(b));
        app.close_form(f);
        app.process_messages();
    }

    #[test]
    fn transitions_win32_rapid_switches_resize_and_reduced_motion() {
        let _g = motion(false);
        let (mut app, f, pc, [a, b]) = real_form(Transition::SlideLeft, 2000);
        let pch = hwnd(&app, pc);
        select(&mut app, pc, b);
        app.sync();
        let first = find_overlay(pch);
        assert!(!first.is_null());
        if let Ok(dir) = std::env::var("CCL_TRANSITION_PNG") {
            let mid = wt::frame_at(pc, 0.15).expect("a frame");
            std::fs::write(
                format!("{dir}/transition-win32-slide-mid.png"),
                mid.save_png(),
            )
            .unwrap();
        }
        // A second switch ends the first transition and starts its own.
        select(&mut app, pc, a);
        app.sync();
        let second = find_overlay(pch);
        assert!(!second.is_null());
        unsafe {
            assert!(
                !(IsWindow(first) != 0 && first != second),
                "the first overlay went"
            );
            assert_ne!(IsWindowVisible(hwnd(&app, a)), 0);
        }
        // Resizing the container ends it at once.
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(-30000, -30000, 360, 260);
        app.sync();
        app.process_messages();
        assert!(!app.transition_active(pc), "a resize ends the transition");
        assert!(find_overlay(pch).is_null());
        // finish_transitions ends one at once.
        select(&mut app, pc, b);
        app.sync();
        assert!(app.transition_active(pc));
        app.finish_transitions(Some(pc));
        assert!(find_overlay(pch).is_null() && !app.transition_active(pc));
        // Reduced motion: no overlay at all.
        set_reduced_motion(Some(true));
        select(&mut app, pc, a);
        assert!(find_overlay(pch).is_null(), "reduced motion: no overlay");
        assert!(!app.transition_active(pc));
        app.sync();
        unsafe {
            assert_ne!(IsWindowVisible(hwnd(&app, a)), 0);
        }
        set_reduced_motion(None);
        app.close_form(f);
        app.process_messages();
    }

    #[test]
    fn transitions_win32_alert_fades_in_and_out() {
        let _g = motion(false);
        let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
        let f = app.create_form::<Form>();
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(-30000, -30000, 200, 100);
        app.show_form(f);
        let al = app.create::<ccl::notifier::DesktopAlert>(Some(f.id()));
        {
            let a = app.get_mut::<ccl::notifier::DesktopAlert>(al).unwrap();
            a.set_transition(Transition::Fade);
            a.set_transition_duration(120);
            a.set_location(ccl::notifier::AlertLocation::TopLeft);
            a.set_display_duration(0);
        }
        app.with_taken_as::<ccl::notifier::DesktopAlert, _>(al, |app, a| a.execute(app));
        let w = app
            .get::<ccl::notifier::DesktopAlert>(al)
            .unwrap()
            .window()
            .unwrap();
        // Off the screen as well.
        let wh = hwnd(&app, w);
        unsafe {
            SetWindowPos(
                wh,
                std::ptr::null_mut(),
                -30000,
                -29000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            assert_ne!(
                GetWindowLongW(wh, GWL_EXSTYLE) as u32 & WS_EX_LAYERED,
                0,
                "fades with its layered alpha"
            );
        }
        assert!(app.transition_active(w));
        run_out(&mut app, w);
        assert!(!app.transition_active(w));
        app.with_taken_as::<ccl::notifier::DesktopAlert, _>(al, |app, a| a.close(app));
        assert!(app.transition_active(w), "fading out");
        assert!(app.exists(w), "still there while it fades");
        let t0 = Instant::now();
        while app.exists(w) && t0.elapsed() < Duration::from_secs(3) {
            app.process_messages();
            app.idle();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.exists(w), "closed after the fade");
        app.close_form(f);
        app.process_messages();
    }

    /// The frames of every transition at 192 DPI, light and dark, composed
    /// from two painted pages: the slides move by exactly their share of
    /// the width, the fade mixes, nothing is black.  With
    /// `CCL_TRANSITION_PNG` set, the frames are saved there.
    #[test]
    fn transitions_frames_at_192_dpi() {
        let dir = std::env::var("CCL_TRANSITION_PNG").ok();
        for (theme, back, card, text) in [
            (
                "light",
                Color::Rgb(250, 250, 250),
                Color::Rgb(0, 120, 212),
                Color::Rgb(20, 20, 20),
            ),
            (
                "dark",
                Color::Rgb(32, 32, 32),
                Color::Rgb(96, 205, 255),
                Color::Rgb(240, 240, 240),
            ),
        ] {
            let page = |title: &str, accent: Color, x: i32| {
                wt::render(240, 160, 192, |c| {
                    c.fill_rect(Rect::new(0, 0, 240, 160), back);
                    c.fill_rect(Rect::new(x, 40, x + 90, 120), accent);
                    c.text_out(Point::new(12, 10), title, &Font::default(), text);
                })
                .unwrap()
            };
            let old = page("Page one", card, 16);
            let new = page("Page two", Color::Rgb(200, 60, 60), 130);
            assert_eq!(
                (old.width, old.height),
                (480, 320),
                "192 DPI: twice the logical size"
            );
            let mut strip: Vec<Image> = Vec::new();
            for kind in [
                Transition::Fade,
                Transition::SlideLeft,
                Transition::SlideRight,
                Transition::SlideUp,
                Transition::SlideDown,
                Transition::Zoom,
            ] {
                for t in [0.25, 0.5, 0.75] {
                    let img = wt::compose_images(&old, &new, kind, t).unwrap();
                    let black = img.pixels.iter().filter(|p| *p & 0xFF_FFFF == 0).count();
                    assert_eq!(black, 0, "{theme} {kind:?} {t}: no black pixels");
                    strip.push(img);
                }
                let half = wt::compose_images(&old, &new, kind, 0.5).unwrap();
                let (w, h) = (half.width, half.height);
                match kind {
                    Transition::SlideLeft => {
                        assert_eq!(
                            half.pixel(0, 100),
                            old.pixel(w / 2, 100),
                            "old moved left by half"
                        );
                        assert_eq!(
                            half.pixel(w / 2, 100),
                            new.pixel(0, 100),
                            "new at the middle"
                        );
                        assert_eq!(half.pixel(w - 1, 250), new.pixel(w / 2 - 1, 250));
                    }
                    Transition::SlideRight => {
                        assert_eq!(half.pixel(w / 2, 100), old.pixel(0, 100));
                        assert_eq!(half.pixel(0, 100), new.pixel(w / 2, 100));
                    }
                    Transition::SlideUp => {
                        assert_eq!(half.pixel(100, 0), old.pixel(100, h / 2));
                        assert_eq!(half.pixel(100, h / 2), new.pixel(100, 0));
                    }
                    Transition::SlideDown => {
                        assert_eq!(half.pixel(100, h / 2), old.pixel(100, 0));
                        assert_eq!(half.pixel(100, 0), new.pixel(100, h / 2));
                    }
                    Transition::Fade => {
                        let (o, n, m) = (
                            old.pixel(100, 160),
                            new.pixel(100, 160),
                            half.pixel(100, 160),
                        );
                        for sh in [0, 8, 16] {
                            let (o, n, m) = ((o >> sh) & 255, (n >> sh) & 255, (m >> sh) & 255);
                            assert!(
                                m.abs_diff((o + n) / 2) <= 3,
                                "{theme}: half way is the mean ({o} {n} {m})"
                            );
                        }
                    }
                    _ => {
                        // The zoom keeps the old page at the edges.
                        assert_eq!(half.pixel(0, 0), old.pixel(0, 0));
                    }
                }
            }
            if let Some(dir) = &dir {
                // One sheet per theme: a row per kind, a column per step.
                let (w, h) = (old.width, old.height);
                let mut sheet = Image::filled(w * 3 + 8, h * 6 + 20, 0xFF80_8080);
                for (i, img) in strip.iter().enumerate() {
                    let (cx, cy) = ((i % 3) as i32 * (w + 4), (i / 3) as i32 * (h + 4));
                    for y in 0..h {
                        for x in 0..w {
                            sheet.set_pixel(cx + x, cy + y, img.pixel(x, y));
                        }
                    }
                }
                std::fs::write(
                    format!("{dir}/transition-frames-192dpi-{theme}.png"),
                    sheet.save_png(),
                )
                .unwrap();
            }
        }
    }
}
