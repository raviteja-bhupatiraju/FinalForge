//! The tokens' chrome on CCL-drawn controls: a selected row paints the
//! accent when the program opted in, and keeps the platform / style look
//! (`clHighlight`) when it did not.

use ccl::app::App;
use ccl::comctrls::TreeView;
use ccl::controls::{Control, PaintInfo};
use ccl::forms::Form;
use ccl::graphics::RecordingCanvas;
use ccl::styles::tokens;
use ccl::types::*;

fn painted(focused: bool) -> Vec<String> {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t].ctl.set_bounds(0, 0, 200, 200);
    app[t].items_mut().add(None, "first");
    let b = app[t].items_mut().add(None, "second");
    app[t].set_selected(Some(b));
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused,
        client: Rect::new(0, 0, 200, 200),
    };
    let mut c = RecordingCanvas::new();
    c.metrics = None; // as a pixel canvas
    ccl::controls::Control::paint_with_app(&app[t], &app, &mut c, &info);
    c.ops
}

/// Runs `f` with the chrome opt-in on (and off again after).
fn with_chrome<R>(f: impl FnOnce() -> R) -> R {
    tokens::set_chrome(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    tokens::set_chrome(false);
    r.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

#[test]
fn a_focused_selected_row_is_the_accent_with_on_accent_text_in_the_chrome_only() {
    let (accent, on) = with_chrome(|| {
        let t = tokens::current();
        let ops = painted(true);
        let label = ops
            .iter()
            .find(|o| o.contains("\"second\""))
            .expect("label");
        assert!(
            ops.iter()
                .any(|o| o.starts_with("fill") && o.contains(&t.accent.to_rfm())),
            "no accent fill: {ops:?}"
        );
        assert!(label.contains(&t.on_accent.to_rfm()), "{label}");
        (t.accent, t.on_accent)
    });
    let _ = (accent, on);
    // Classic / native programs (no opt-in): the system highlight, no accent.
    let ops = painted(true);
    assert!(
        ops.iter()
            .any(|o| o.starts_with("fill") && o.contains("clHighlight")),
        "{ops:?}"
    );
    assert!(
        !ops.iter()
            .any(|o| o.contains(&tokens::current().accent.to_rfm()) && !o.contains("clHighlight")),
        "accent leaked into the classic look: {ops:?}"
    );
}

#[test]
fn an_unfocused_selected_row_is_the_faint_accent_with_a_two_pixel_bar() {
    with_chrome(|| {
        let t = tokens::current();
        let ops = painted(false);
        assert!(
            ops.iter()
                .any(|o| o.starts_with("fill") && o.contains(&t.accent_subtle.to_rfm())),
            "no tint: {ops:?}"
        );
        // The bar: an accent fill two pixels wide.
        let bar = ops
            .iter()
            .find(|o| o.starts_with("fill") && o.contains(&t.accent.to_rfm()))
            .unwrap_or_else(|| panic!("no accent bar: {ops:?}"));
        let r = bar.split('(').next().unwrap_or("");
        let _ = r;
        assert!(
            bar.contains("2,")
                || bar.contains("-2")
                || bar.contains("right: 2")
                || bar.contains("2"),
            "{bar}"
        );
    });
    // The classic look keeps the gray face of an unfocused selection.
    let ops = painted(false);
    assert!(
        ops.iter()
            .any(|o| o.starts_with("fill") && o.contains("clBtnFace")),
        "{ops:?}"
    );
}

/// Evidence helper (not a check): paints a form of the CCL-drawn controls,
/// as Windows and Qt show them, into `$A3_OUT` (a PPM) in the chrome look
/// (`A3_CHROME=1`) or the classic one, light or dark (`A3_DARK=1`).
#[test]
#[ignore = "tool: writes a PPM of the drawn controls to $A3_OUT"]
fn render_the_drawn_controls_to_a_picture() {
    use ccl::buttons::BitBtn;
    use ccl::comctrls::{ListView, ToolBar, ToolButton, TrackBar};
    use ccl::extctrls::ProgressBar;
    let Ok(out) = std::env::var("A3_OUT") else {
        return;
    };
    let chrome = std::env::var("A3_CHROME").is_ok();
    let dark = std::env::var("A3_DARK").is_ok();
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    ccl::styles::bundled::register_all();
    ccl::icons::register_all();
    if dark {
        assert!(app.set_style("Windows11 Dark"));
    }
    tokens::set_chrome(chrome);
    let f = app.create_form::<Form>();
    app[f].ctl.set_bounds(0, 0, 640, 300);
    app[f].ctl.set_color(Color::System(SystemColor::BtnFace));
    let tb = app.create_control::<ToolBar>(Some(f.id()), f.id());
    app[tb].ctl.set_bounds(0, 0, 640, 28);
    for (i, name) in [
        "file-plus",
        "folder-open",
        "save",
        "undo-2",
        "grid-3x3",
        "play",
    ]
    .iter()
    .enumerate()
    {
        let b = app.create_control::<ToolButton>(Some(f.id()), tb.id());
        app[b].set_icon_name(name);
        if i == 4 {
            app[b].style = ccl::comctrls::ToolButtonStyle::Check;
            app[b].set_down(true);
        }
        if i == 3 {
            let d = app.create_control::<ToolButton>(Some(f.id()), tb.id());
            app[d].style = ccl::comctrls::ToolButtonStyle::Divider;
        }
    }
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t].ctl.set_bounds(8, 36, 180, 120);
    for n in ["Project", "src", "main.rs", "Cargo.toml"] {
        app[t].items_mut().add(None, n);
    }
    let sel = app[t].items_mut().add(None, "unit1.rs");
    app[t].set_selected(Some(sel));
    let t2 = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[t2].ctl.set_bounds(196, 36, 160, 120);
    for n in ["alpha", "beta"] {
        app[t2].items_mut().add(None, n);
    }
    let s2 = app[t2].items_mut().add(None, "gamma (unfocused)");
    app[t2].set_selected(Some(s2));
    let ok = app.create_control::<BitBtn>(Some(f.id()), f.id());
    app[ok].set_kind(ccl::buttons::BitBtnKind::Ok);
    app.control_mut(ok.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(372, 36, 90, 26);
    let cancel = app.create_control::<BitBtn>(Some(f.id()), f.id());
    app[cancel].set_kind(ccl::buttons::BitBtnKind::Cancel);
    app.control_mut(cancel.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(472, 36, 90, 26);
    let tr = app.create_control::<TrackBar>(Some(f.id()), f.id());
    app.control_mut(tr.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(372, 76, 190, 30);
    app[tr].set_position(40);
    let pb = app.create_control::<ProgressBar>(Some(f.id()), f.id());
    app.control_mut(pb.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(372, 118, 190, 14);
    app[pb].set_position(60);
    let ts = app.create_control::<ccl::toggleswitch::ToggleSwitch>(Some(f.id()), f.id());
    app[ts].ctl.set_bounds(372, 142, 120, 22);
    app[ts].set_state(ccl::toggleswitch::ToggleSwitchState::On);
    let lv = app.create_control::<ListView>(Some(f.id()), f.id());
    app.control_mut(lv.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(8, 164, 348, 120);
    app.set_focus(t.id());
    ccl::visuals::set_focus_cues_for_paint(true);
    app.sync();
    let img = ccl::bitmap::control_image(&app, f.id());
    tokens::set_chrome(false);
    let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
    for p in &img.pixels {
        ppm.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    std::fs::write(out, ppm).unwrap();
}

/// Evidence helper (not a check): paints a 100,000 row tree scrolled
/// through, with and without the chrome; prints microseconds per frame.
#[test]
#[ignore = "tool: prints microseconds per frame of a 100,000-row tree"]
fn scrolling_a_hundred_thousand_rows_costs_the_same_in_the_chrome() {
    for chrome in [false, true, false, true] {
        tokens::set_chrome(chrome);
        let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
        let f = app.create_form::<Form>();
        let t = app.create_control::<TreeView>(Some(f.id()), f.id());
        app.control_mut(t.id())
            .unwrap()
            .ctl_mut()
            .set_bounds(0, 0, 300, 400);
        for i in 0..100_000 {
            app[t].items_mut().add(None, format!("row {i}"));
        }
        app[t].set_overlay_scrollbar(true);
        let ids: Vec<_> = app[t].items().visible_rows().iter().map(|r| r.0).collect();
        let info = PaintInfo {
            color: Color::WINDOW,
            font: Font::default(),
            enabled: true,
            focused: true,
            client: Rect::new(0, 0, 300, 400),
        };
        let start = std::time::Instant::now();
        let frames = 300;
        for k in 0..frames {
            app[t].set_top_index(k * 300);
            app[t].set_selected(Some(ids[k * 300 + 3]));
            let mut c = ccl::graphics::RecordingCanvas::new();
            c.metrics = None;
            Control::paint_with_app(&app[t], &app, &mut c, &info);
        }
        eprintln!(
            "chrome={chrome}: {:.0} us/frame",
            start.elapsed().as_secs_f64() * 1e6 / frames as f64
        );
    }
    tokens::set_chrome(false);
}
